//! D-Bus protocol helpers for `org.freedesktop.portal.ScreenCast` negotiation.

use std::collections::HashMap;
use std::os::fd::OwnedFd;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use emumble_core::error::EmumbleError;
use tokio::sync::Notify;
use tracing::warn;
use zbus::proxy::SignalStream;
use zbus::{
    Array, Connection, Fd, ObjectPath, OwnedObjectPath, OwnedVariant, Proxy, Structure, Variant,
};

use crate::platform::linux::WaylandPortalPipeWireConfig;
use crate::traits::{MediaError, ScreenCaptureConfig};

pub(super) const PORTAL_BUS: &str = "org.freedesktop.portal.Desktop";
pub(super) const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
pub(super) const SCREENCAST_IFACE: &str = "org.freedesktop.portal.ScreenCast";
pub(super) const REQUEST_IFACE: &str = "org.freedesktop.portal.Request";
pub(super) const SESSION_IFACE: &str = "org.freedesktop.portal.Session";

pub(super) const PORTAL_CALL_TIMEOUT: Duration = Duration::from_secs(15);
const PORTAL_USER_PROMPT_TIMEOUT: Duration = Duration::from_secs(120);

static TOKEN_COUNTER: AtomicU64 = AtomicU64::new(1);

pub(super) struct PortalOpened {
    pub(super) node_id: u32,
    pub(super) pipewire_fd: OwnedFd,
    pub(super) restore_token: Option<String>,
}

pub(super) async fn negotiate_screencast(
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

    let req_tok = next_token("req");
    let sess_tok = next_token("sess");
    let req_path = format!("/org/freedesktop/portal/desktop/request/{sender_segment}/{req_tok}");
    let mut create_sig = subscribe_request_response(conn, &req_path).await?;
    let mut create_opts: HashMap<&str, Variant<'_>> = HashMap::new();
    create_opts.insert("handle_token", Variant::from(req_tok.as_str()));
    create_opts.insert("session_handle_token", Variant::from(sess_tok.as_str()));
    let _: (OwnedObjectPath,) = tokio::time::timeout(
        PORTAL_CALL_TIMEOUT,
        sc_proxy.call("CreateSession", &(create_opts,)),
    )
    .await
    .map_err(|_| MediaError::BackendUnavailable("portal CreateSession timed out".to_owned()))?
    .map_err(|e| MediaError::BackendUnavailable(format!("portal CreateSession failed: {e}")))?;

    let create_res =
        await_request_response(&mut create_sig, PORTAL_CALL_TIMEOUT, stop_notify).await?;
    let session_handle_str = extract_string(&create_res, "session_handle").ok_or_else(|| {
        MediaError::BackendUnavailable("portal CreateSession missing session_handle".to_owned())
    })?;
    let session_path = OwnedObjectPath::try_from(session_handle_str).map_err(|e| {
        MediaError::BackendUnavailable(format!("invalid portal session_handle path: {e}"))
    })?;

    let sel_tok = next_token("req");
    let sel_path = format!("/org/freedesktop/portal/desktop/request/{sender_segment}/{sel_tok}");
    let mut sel_sig = subscribe_request_response(conn, &sel_path).await?;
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
    let _: (OwnedObjectPath,) = tokio::time::timeout(
        PORTAL_CALL_TIMEOUT,
        sc_proxy.call("SelectSources", &(session_path.as_ref(), sel_opts)),
    )
    .await
    .map_err(|_| MediaError::BackendUnavailable("portal SelectSources timed out".to_owned()))?
    .map_err(|e| MediaError::BackendUnavailable(format!("portal SelectSources failed: {e}")))?;
    let _ = await_request_response(&mut sel_sig, PORTAL_CALL_TIMEOUT, stop_notify).await?;

    let start_tok = next_token("req");
    let start_path =
        format!("/org/freedesktop/portal/desktop/request/{sender_segment}/{start_tok}");
    let mut start_sig = subscribe_request_response(conn, &start_path).await?;
    let mut start_opts: HashMap<&str, Variant<'_>> = HashMap::new();
    start_opts.insert("handle_token", Variant::from(start_tok.as_str()));
    let _: (OwnedObjectPath,) = tokio::time::timeout(
        PORTAL_CALL_TIMEOUT,
        sc_proxy.call("Start", &(session_path.as_ref(), "", start_opts)),
    )
    .await
    .map_err(|_| MediaError::BackendUnavailable("portal Start timed out".to_owned()))?
    .map_err(|e| MediaError::BackendUnavailable(format!("portal Start failed: {e}")))?;
    let start_res =
        await_request_response(&mut start_sig, PORTAL_USER_PROMPT_TIMEOUT, stop_notify).await?;

    let node_id = extract_first_stream_node(&start_res).ok_or_else(|| {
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
            node_id,
            pipewire_fd,
            restore_token,
        },
        session_path,
    ))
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

pub(super) async fn close_portal_session(proxy: &Proxy<'_>) {
    let _ = tokio::time::timeout(Duration::from_secs(2), proxy.call_method("Close", &())).await;
}

pub(super) async fn next_signal(stream: &mut SignalStream<'_>) -> Option<zbus::Message> {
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

fn extract_string(map: &HashMap<String, OwnedVariant>, key: &str) -> Option<String> {
    let val = map.get(key)?;
    <&str>::try_from(val).ok().map(str::to_owned).or_else(|| {
        <&ObjectPath<'_>>::try_from(val)
            .ok()
            .map(|p| p.as_str().to_owned())
    })
}

fn extract_first_stream_node(map: &HashMap<String, OwnedVariant>) -> Option<u32> {
    let val = map.get("streams")?;
    let arr: &Array<'_> = <&Array<'_>>::try_from(val).ok()?;
    for item in arr.iter() {
        if let Variant::Structure(s) = item
            && let Some(Variant::U32(node_id)) = s.fields().first()
        {
            return Some(*node_id);
        }
        if let Ok(s) = <&Structure<'_>>::try_from(item)
            && let Some(Variant::U32(node_id)) = s.fields().first()
        {
            return Some(*node_id);
        }
    }
    warn!("portal Start streams array contained no recognizable node entry");
    None
}
