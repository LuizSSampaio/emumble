//! `org.freedesktop.portal.ScreenCast` D-Bus negotiation, response parsing, and session thread.

use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use emumble_core::error::EmumbleError;
use tokio::sync::{Notify, mpsc};
use tracing::debug;
use zbus::proxy::SignalStream;
use zbus::{
    Array, Connection, DynamicType, Fd, ObjectPath, OwnedObjectPath, OwnedVariant, Proxy,
    Structure, Variant,
};

use crate::hal::CaptureSessionEvent;
use crate::platform::linux::WaylandPortalPipeWireConfig;
use crate::platform::session::spawn_with_ready;
use crate::traits::{MediaError, ScreenCaptureConfig};

const PORTAL_BUS: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const SCREENCAST_IFACE: &str = "org.freedesktop.portal.ScreenCast";
const REQUEST_IFACE: &str = "org.freedesktop.portal.Request";
const SESSION_IFACE: &str = "org.freedesktop.portal.Session";

const PORTAL_CALL_TIMEOUT: Duration = Duration::from_secs(15);
const PORTAL_USER_PROMPT_TIMEOUT: Duration = Duration::from_secs(120);

static TOKEN_COUNTER: AtomicU64 = AtomicU64::new(1);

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

struct PortalOpened {
    node_id: u32,
    pipewire_serial: Option<u64>,
    pipewire_fd: OwnedFd,
    restore_token: Option<String>,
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

    let (opened, thread) = spawn_with_ready(
        "emumble-wayland-portal",
        "wayland portal",
        move |ready_tx| {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                let _ = ready_tx.send(Err(
                    "failed to build private tokio runtime for wayland portal".to_owned(),
                ));
                return;
            };
            rt.block_on(run_portal_lifecycle(
                portal_cfg,
                capture_cfg,
                event_tx,
                stop_flag_for_thread,
                stop_for_thread,
                ready_tx,
            ));
        },
    )?;

    Ok(PortalSessionHandle {
        node_id: opened.node_id,
        pipewire_serial: opened.pipewire_serial,
        pipewire_fd: opened.pipewire_fd,
        restore_token: opened.restore_token,
        stop_flag,
        stop_notify,
        thread: Some(thread),
    })
}

async fn run_portal_lifecycle(
    portal_cfg: WaylandPortalPipeWireConfig,
    capture_cfg: ScreenCaptureConfig,
    event_tx: mpsc::Sender<CaptureSessionEvent>,
    stop_flag: Arc<AtomicBool>,
    stop_notify: Arc<Notify>,
    ready_tx: std::sync::mpsc::SyncSender<Result<PortalOpened, String>>,
) {
    let conn = match tokio::time::timeout(PORTAL_CALL_TIMEOUT, Connection::session()).await {
        Ok(Ok(conn)) => conn,
        Ok(Err(err)) => {
            let _ = ready_tx.send(Err(format!("failed to connect to session d-bus: {err}")));
            return;
        }
        Err(_) => {
            let _ = ready_tx.send(Err("timed out connecting to session d-bus".to_owned()));
            return;
        }
    };

    let (opened, session_path) =
        match negotiate_screencast(&conn, &portal_cfg, &capture_cfg, &stop_notify).await {
            Ok(res) => res,
            Err(err) => {
                let _ = ready_tx.send(Err(err.to_string()));
                return;
            }
        };

    let session_proxy =
        match Proxy::new(&conn, PORTAL_BUS, session_path.as_ref(), SESSION_IFACE).await {
            Ok(proxy) => proxy,
            Err(err) => {
                let _ = ready_tx.send(Err(format!("failed to create portal session proxy: {err}")));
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

async fn negotiate_screencast(
    conn: &Connection,
    portal_cfg: &WaylandPortalPipeWireConfig,
    capture_cfg: &ScreenCaptureConfig,
    stop_notify: &Notify,
) -> Result<(PortalOpened, OwnedObjectPath), EmumbleError> {
    let sc_proxy = Proxy::new(conn, PORTAL_BUS, PORTAL_PATH, SCREENCAST_IFACE)
        .await
        .map_err(|e| {
            MediaError::BackendUnavailable(format!("portal screencast proxy error: {e}"))
        })?;
    let sender_segment = sender_dbus_segment(conn)?;
    let caller = PortalCaller {
        conn,
        sc_proxy: &sc_proxy,
        sender_segment: &sender_segment,
        stop_notify,
    };

    let create_tok = next_token("req");
    let sess_tok = next_token("sess");
    let mut create_opts: HashMap<&str, Variant<'_>> = HashMap::new();
    create_opts.insert("handle_token", Variant::from(create_tok.as_str()));
    create_opts.insert("session_handle_token", Variant::from(sess_tok.as_str()));
    let create_res = caller
        .request(
            &create_tok,
            "CreateSession",
            &(create_opts,),
            PORTAL_CALL_TIMEOUT,
        )
        .await?;
    let session_handle_str = extract_string(&create_res, "session_handle").ok_or_else(|| {
        MediaError::BackendUnavailable("portal CreateSession missing session_handle".to_owned())
    })?;
    let session_path = OwnedObjectPath::try_from(session_handle_str).map_err(|e| {
        MediaError::BackendUnavailable(format!("invalid portal session_handle path: {e}"))
    })?;

    let sel_tok = next_token("req");
    let cursor_mode: u32 = if capture_cfg.include_cursor && portal_cfg.cursor_mode_embedded {
        2
    } else {
        1
    };
    let persist_mode: u32 = if portal_cfg.persist_restore_token {
        2
    } else {
        0
    };
    let restore = capture_cfg
        .persist_token
        .as_deref()
        .or(portal_cfg.restore_token.as_deref());
    let mut sel_opts: HashMap<&str, Variant<'_>> = HashMap::new();
    sel_opts.insert("handle_token", Variant::from(sel_tok.as_str()));
    sel_opts.insert("types", Variant::from(3u32));
    sel_opts.insert("multiple", Variant::from(false));
    sel_opts.insert("cursor_mode", Variant::from(cursor_mode));
    sel_opts.insert("persist_mode", Variant::from(persist_mode));
    if let Some(tok) = restore {
        sel_opts.insert("restore_token", Variant::from(tok));
    }
    let _ = caller
        .request(
            &sel_tok,
            "SelectSources",
            &(session_path.as_ref(), sel_opts),
            PORTAL_CALL_TIMEOUT,
        )
        .await?;

    let start_tok = next_token("req");
    let mut start_opts: HashMap<&str, Variant<'_>> = HashMap::new();
    start_opts.insert("handle_token", Variant::from(start_tok.as_str()));
    let start_res = caller
        .request(
            &start_tok,
            "Start",
            &(session_path.as_ref(), "", start_opts),
            PORTAL_USER_PROMPT_TIMEOUT,
        )
        .await?;

    let stream = extract_first_stream(&start_res).ok_or_else(|| {
        MediaError::BackendUnavailable("portal Start returned zero PipeWire streams".to_owned())
    })?;
    let restore_token = extract_string(&start_res, "restore_token");

    let empty_opts: HashMap<&str, Variant<'_>> = HashMap::new();
    let pw_fd: zbus::OwnedFd = tokio::time::timeout(
        PORTAL_CALL_TIMEOUT,
        sc_proxy.call("OpenPipeWireRemote", &(session_path.as_ref(), empty_opts)),
    )
    .await
    .map_err(|_| MediaError::BackendUnavailable("portal OpenPipeWireRemote timed out".to_owned()))?
    .map_err(|e| MediaError::BackendUnavailable(format!("OpenPipeWireRemote failed: {e}")))?;
    let pipewire_fd = OwnedFd::try_from(Fd::from(pw_fd)).map_err(|e| {
        MediaError::BackendUnavailable(format!("failed to extract PipeWire fd: {e}"))
    })?;

    Ok((
        PortalOpened {
            node_id: stream.node_id,
            pipewire_serial: stream.pipewire_serial,
            pipewire_fd,
            restore_token,
        },
        session_path,
    ))
}

struct PortalCaller<'a> {
    conn: &'a Connection,
    sc_proxy: &'a Proxy<'a>,
    sender_segment: &'a str,
    stop_notify: &'a Notify,
}

impl PortalCaller<'_> {
    async fn request<B>(
        &self,
        token: &str,
        method: &str,
        body: &B,
        response_timeout: Duration,
    ) -> Result<HashMap<String, OwnedVariant>, EmumbleError>
    where
        B: zbus::export::serde::ser::Serialize + DynamicType,
    {
        let req_path = format!(
            "/org/freedesktop/portal/desktop/request/{}/{token}",
            self.sender_segment
        );
        let mut sig = subscribe_request_response(self.conn, &req_path).await?;
        let _: (OwnedObjectPath,) =
            tokio::time::timeout(PORTAL_CALL_TIMEOUT, self.sc_proxy.call(method, body))
                .await
                .map_err(|_| MediaError::BackendUnavailable(format!("portal {method} timed out")))?
                .map_err(|e| {
                    MediaError::BackendUnavailable(format!("portal {method} failed: {e}"))
                })?;
        await_request_response(&mut sig, response_timeout, self.stop_notify).await
    }
}

async fn subscribe_request_response<'a>(
    conn: &'a Connection,
    path: &str,
) -> Result<SignalStream<'a>, EmumbleError> {
    let owned_path = OwnedObjectPath::try_from(path)
        .map_err(|e| MediaError::BackendUnavailable(format!("invalid portal request path: {e}")))?;
    let proxy = Proxy::new(conn, PORTAL_BUS, owned_path, REQUEST_IFACE)
        .await
        .map_err(|e| MediaError::BackendUnavailable(format!("portal Request proxy failed: {e}")))?;
    proxy.receive_signal("Response").await.map_err(|e| {
        MediaError::BackendUnavailable(format!("Response signal sub failed: {e}")).into()
    })
}

async fn await_request_response(
    stream: &mut SignalStream<'_>,
    timeout: Duration,
    stop_notify: &Notify,
) -> Result<HashMap<String, OwnedVariant>, EmumbleError> {
    let msg = tokio::select! {
        _ = stop_notify.notified() => {
            return Err(MediaError::BackendUnavailable("portal request cancelled".to_owned()).into());
        }
        res = tokio::time::timeout(timeout, next_signal(stream)) => {
            res.map_err(|_| MediaError::BackendUnavailable("portal request timed out".to_owned()))?
                .ok_or_else(|| MediaError::BackendUnavailable("portal response stream ended".to_owned()))?
        }
    };
    let (code, results): (u32, HashMap<String, OwnedVariant>) =
        msg.body().deserialize().map_err(|e| {
            MediaError::BackendUnavailable(format!("portal response decode error: {e}"))
        })?;
    match code {
        0 => Ok(results),
        1 => Err(
            MediaError::BackendUnavailable("wayland screencast prompt cancelled".to_owned()).into(),
        ),
        other => Err(MediaError::BackendUnavailable(format!(
            "wayland portal request failed with code {other}"
        ))
        .into()),
    }
}

async fn close_portal_session(proxy: &Proxy<'_>) {
    let _ = tokio::time::timeout(Duration::from_secs(2), proxy.call_method("Close", &())).await;
}

async fn next_signal(stream: &mut SignalStream<'_>) -> Option<zbus::Message> {
    std::future::poll_fn(|cx| {
        zbus::export::futures_core::stream::Stream::poll_next(Pin::new(stream), cx)
    })
    .await
}

fn sender_dbus_segment(conn: &Connection) -> Result<String, EmumbleError> {
    let unique = conn.unique_name().ok_or_else(|| {
        MediaError::BackendUnavailable("session d-bus connection has no unique name".to_owned())
    })?;
    Ok(unique.as_str().trim_start_matches(':').replace('.', "_"))
}

fn next_token(prefix: &str) -> String {
    let seq = TOKEN_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("emumble_{prefix}_{seq}")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PortalStream {
    node_id: u32,
    pipewire_serial: Option<u64>,
}

fn extract_string(map: &HashMap<String, OwnedVariant>, key: &str) -> Option<String> {
    let val = map.get(key)?;
    <&str>::try_from(val).ok().map(str::to_owned).or_else(|| {
        <&ObjectPath<'_>>::try_from(val)
            .ok()
            .map(|p| p.as_str().to_owned())
    })
}

fn extract_first_stream(map: &HashMap<String, OwnedVariant>) -> Option<PortalStream> {
    let val = map.get("streams")?;
    let arr: &Array<'_> = <&Array<'_>>::try_from(val).ok()?;
    for item in arr.iter() {
        let Some(structure) = structure_of(item) else {
            continue;
        };
        let node_id = match structure.fields().first() {
            Some(Variant::U32(node_id)) => *node_id,
            _ => continue,
        };
        let pipewire_serial = structure
            .fields()
            .get(1)
            .and_then(|props| dict_property(props, "pipewire-serial"))
            .and_then(u64_value);
        return Some(PortalStream {
            node_id,
            pipewire_serial,
        });
    }
    None
}

fn structure_of<'v, 'a>(value: &'v Variant<'a>) -> Option<&'v Structure<'a>> {
    match value {
        Variant::Structure(structure) => Some(structure),
        Variant::Variant(inner) => match inner.as_ref() {
            Variant::Structure(structure) => Some(structure),
            _ => None,
        },
        _ => None,
    }
}

fn dict_property<'v, 'a>(value: &'v Variant<'a>, key: &str) -> Option<&'v Variant<'a>> {
    let dict = match value {
        Variant::Dict(dict) => dict,
        Variant::Variant(inner) => match inner.as_ref() {
            Variant::Dict(dict) => dict,
            _ => return None,
        },
        _ => return None,
    };
    for (entry_key, entry_value) in dict.iter() {
        let matches = <&str>::try_from(entry_key)
            .map(|name| name == key)
            .unwrap_or(false);
        if matches {
            return Some(unwrap_variant(entry_value));
        }
    }
    None
}

fn unwrap_variant<'v, 'a>(value: &'v Variant<'a>) -> &'v Variant<'a> {
    match value {
        Variant::Variant(inner) => unwrap_variant(inner),
        other => other,
    }
}

fn u64_value(value: &Variant<'_>) -> Option<u64> {
    match value {
        Variant::U64(v) => Some(*v),
        Variant::U32(v) => Some(u64::from(*v)),
        Variant::Variant(inner) => u64_value(inner),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own(variant: Variant<'static>) -> OwnedVariant {
        OwnedVariant::try_from(variant).expect("owned variant")
    }

    #[test]
    fn extract_string_accepts_str_and_object_path_only() {
        let mut map = HashMap::new();
        map.insert("text".to_owned(), own(Variant::from("value")));
        map.insert(
            "path".to_owned(),
            own(Variant::from(ObjectPath::try_from("/a/b").unwrap())),
        );
        map.insert("number".to_owned(), own(Variant::from(7u32)));
        assert_eq!(extract_string(&map, "text").as_deref(), Some("value"));
        assert_eq!(extract_string(&map, "path").as_deref(), Some("/a/b"));
        assert_eq!(extract_string(&map, "number"), None);
        assert_eq!(extract_string(&map, "missing"), None);
    }

    #[test]
    fn extract_first_stream_reads_node_id_and_optional_pipewire_serial() {
        let mut props: HashMap<&str, Variant<'_>> = HashMap::new();
        props.insert("pipewire-serial", Variant::from(987_654u64));
        let streams = vec![(42u32, props)];
        let mut map = HashMap::new();
        map.insert("streams".to_owned(), own(Variant::from(streams)));
        assert_eq!(
            extract_first_stream(&map),
            Some(PortalStream {
                node_id: 42,
                pipewire_serial: Some(987_654),
            })
        );
    }

    #[test]
    fn extract_first_stream_tolerates_missing_serial_and_malformed_entries() {
        let empty_props: HashMap<&str, Variant<'_>> = HashMap::new();
        let streams = vec![(7u32, empty_props)];
        let mut map = HashMap::new();
        map.insert("streams".to_owned(), own(Variant::from(streams)));
        assert_eq!(
            extract_first_stream(&map),
            Some(PortalStream {
                node_id: 7,
                pipewire_serial: None,
            })
        );

        let mut empty_arr: Vec<(u32, HashMap<&str, Variant<'_>>)> = Vec::new();
        let mut empty = HashMap::new();
        empty.insert(
            "streams".to_owned(),
            own(Variant::from(std::mem::take(&mut empty_arr))),
        );
        assert_eq!(extract_first_stream(&empty), None);

        let mut wrong = HashMap::new();
        wrong.insert("streams".to_owned(), own(Variant::from("not-an-array")));
        assert_eq!(extract_first_stream(&wrong), None);
        assert_eq!(extract_first_stream(&HashMap::new()), None);
    }
}
