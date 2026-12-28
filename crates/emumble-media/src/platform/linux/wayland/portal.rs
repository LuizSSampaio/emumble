//! Sync-to-async `org.freedesktop.portal.ScreenCast` runner on a private thread.

use std::os::fd::OwnedFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc as std_mpsc};
use std::thread::JoinHandle;

use emumble_core::error::EmumbleError;
use tokio::sync::{Notify, mpsc};
use tracing::debug;
use zbus::{Connection, Proxy};

use super::portal_dbus::{
    PORTAL_BUS, PORTAL_CALL_TIMEOUT, PortalOpened, SESSION_IFACE, close_portal_session,
    negotiate_screencast, next_signal,
};
use crate::hal::CaptureSessionEvent;
use crate::platform::linux::WaylandPortalPipeWireConfig;
use crate::traits::{MediaError, ScreenCaptureConfig};

/// Result of a negotiated Wayland ScreenCast portal session.
pub struct PortalSessionHandle {
    pub node_id: u32,
    pub pipewire_serial: Option<u64>,
    pub pipewire_fd: OwnedFd,
    pub restore_token: Option<String>,
    stop_flag: Arc<AtomicBool>,
    stop_notify: Arc<Notify>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for PortalSessionHandle {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        self.stop_notify.notify_one();
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

/// Runs the `xdg-desktop-portal` ScreenCast negotiation on a dedicated OS thread with a
/// private single-threaded Tokio runtime (safe to invoke from inside any Tokio worker).
pub fn open_portal_screencast(
    portal_cfg: &WaylandPortalPipeWireConfig,
    capture_cfg: &ScreenCaptureConfig,
    event_tx: mpsc::Sender<CaptureSessionEvent>,
) -> Result<PortalSessionHandle, EmumbleError> {
    let portal_cfg = portal_cfg.clone();
    let capture_cfg = capture_cfg.clone();
    let stop_flag = Arc::new(AtomicBool::new(false));
    let stop_flag_for_thread = Arc::clone(&stop_flag);
    let stop_notify = Arc::new(Notify::new());
    let stop_for_thread = Arc::clone(&stop_notify);
    let (ready_tx, ready_rx) = std_mpsc::sync_channel::<Result<PortalOpened, EmumbleError>>(1);

    let thread = std::thread::Builder::new()
        .name("emumble-wayland-portal".to_owned())
        .spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                let _ = ready_tx.send(Err(MediaError::BackendUnavailable(
                    "failed to build private tokio runtime for wayland portal".to_owned(),
                )
                .into()));
                return;
            };

            rt.block_on(async move {
                run_portal_lifecycle(
                    portal_cfg,
                    capture_cfg,
                    event_tx,
                    stop_flag_for_thread,
                    stop_for_thread,
                    ready_tx,
                )
                .await;
            });
        })
        .map_err(|err| {
            MediaError::BackendUnavailable(format!("failed to spawn wayland portal thread: {err}"))
        })?;

    match ready_rx.recv() {
        Ok(Ok(opened)) => Ok(PortalSessionHandle {
            node_id: opened.node_id,
            pipewire_serial: opened.pipewire_serial,
            pipewire_fd: opened.pipewire_fd,
            restore_token: opened.restore_token,
            stop_flag,
            stop_notify,
            thread: Some(thread),
        }),
        Ok(Err(err)) => {
            stop_flag.store(true, Ordering::Release);
            stop_notify.notify_one();
            let _ = thread.join();
            Err(err)
        }
        Err(_) => {
            stop_flag.store(true, Ordering::Release);
            stop_notify.notify_one();
            let _ = thread.join();
            Err(MediaError::BackendUnavailable(
                "wayland portal thread exited before completing handshake".to_owned(),
            )
            .into())
        }
    }
}

async fn run_portal_lifecycle(
    portal_cfg: WaylandPortalPipeWireConfig,
    capture_cfg: ScreenCaptureConfig,
    event_tx: mpsc::Sender<CaptureSessionEvent>,
    stop_flag: Arc<AtomicBool>,
    stop_notify: Arc<Notify>,
    ready_tx: std_mpsc::SyncSender<Result<PortalOpened, EmumbleError>>,
) {
    let conn = match tokio::time::timeout(PORTAL_CALL_TIMEOUT, Connection::session()).await {
        Ok(Ok(conn)) => conn,
        Ok(Err(err)) => {
            let _ = ready_tx.send(Err(MediaError::BackendUnavailable(format!(
                "failed to connect to session d-bus: {err}"
            ))
            .into()));
            return;
        }
        Err(_) => {
            let _ = ready_tx.send(Err(MediaError::BackendUnavailable(
                "timed out connecting to session d-bus".to_owned(),
            )
            .into()));
            return;
        }
    };

    let (opened, session_path) =
        match negotiate_screencast(&conn, &portal_cfg, &capture_cfg, &stop_notify).await {
            Ok(res) => res,
            Err(err) => {
                let _ = ready_tx.send(Err(err));
                return;
            }
        };

    let session_proxy =
        match Proxy::new(&conn, PORTAL_BUS, session_path.as_ref(), SESSION_IFACE).await {
            Ok(proxy) => proxy,
            Err(err) => {
                let _ = ready_tx.send(Err(MediaError::BackendUnavailable(format!(
                    "failed to create portal session proxy: {err}"
                ))
                .into()));
                return;
            }
        };
    let closed_stream = session_proxy.receive_signal("Closed").await.ok();

    if ready_tx.send(Ok(opened)).is_err() || stop_flag.load(Ordering::Acquire) {
        close_portal_session(&session_proxy).await;
        return;
    }

    if let Some(mut stream) = closed_stream {
        tokio::select! {
            _ = stop_notify.notified() => {
                debug!("closing wayland portal session on stop");
                close_portal_session(&session_proxy).await;
            }
            maybe_msg = next_signal(&mut stream) => {
                if maybe_msg.is_some() {
                    let _ = event_tx.try_send(CaptureSessionEvent::Closed {
                        reason: "wayland portal session closed by compositor".to_owned(),
                    });
                }
            }
        }
    } else {
        stop_notify.notified().await;
        close_portal_session(&session_proxy).await;
    }
}
