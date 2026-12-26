//! EWMH (`_NET_CLIENT_LIST`, `_NET_WM_NAME`) window enumeration for X11 capture.

use emumble_core::error::EmumbleError;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, MapState};

use crate::traits::{CaptureSourceInfo, CaptureSourceKind, MediaError};

pub(super) const WINDOW_PREFIX: &str = "x11-window:";

/// Enumerates viewable top-level EWMH windows with titles and geometry.
pub fn enumerate_ewmh_windows<C: Connection>(
    conn: &C,
    root: u32,
) -> Result<Vec<CaptureSourceInfo>, EmumbleError> {
    let net_client_list = intern_atom(conn, b"_NET_CLIENT_LIST")?;
    let net_wm_name = intern_atom(conn, b"_NET_WM_NAME")?;
    let utf8_string = intern_atom(conn, b"UTF8_STRING")?;

    let prop = conn
        .get_property(false, root, net_client_list, AtomEnum::WINDOW, 0, 1024)
        .map_err(|e| MediaError::BackendUnavailable(format!("_NET_CLIENT_LIST error: {e}")))?
        .reply()
        .map_err(|e| MediaError::BackendUnavailable(format!("_NET_CLIENT_LIST reply: {e}")))?;

    let mut windows = Vec::new();
    let Some(iter) = prop.value32() else {
        return Ok(windows);
    };
    for win in iter {
        let Ok(Ok(attrs)) = conn.get_window_attributes(win).map(|c| c.reply()) else {
            continue;
        };
        if attrs.map_state != MapState::VIEWABLE {
            continue;
        }
        let Ok(Ok(geom)) = conn.get_geometry(win).map(|c| c.reply()) else {
            continue;
        };
        if geom.width <= 1 || geom.height <= 1 {
            continue;
        }
        let title = read_window_title(conn, win, net_wm_name, utf8_string)
            .unwrap_or_else(|| format!("Window 0x{win:x}"));
        windows.push(CaptureSourceInfo {
            id: format!("{WINDOW_PREFIX}{win}"),
            title,
            kind: CaptureSourceKind::Window,
            width: u32::from(geom.width),
            height: u32::from(geom.height),
        });
    }
    Ok(windows)
}

fn read_window_title<C: Connection>(
    conn: &C,
    win: u32,
    net_wm_name: u32,
    utf8_string: u32,
) -> Option<String> {
    if let Ok(Ok(reply)) = conn
        .get_property(false, win, net_wm_name, utf8_string, 0, 256)
        .map(|c| c.reply())
        && !reply.value.is_empty()
    {
        let title = String::from_utf8_lossy(&reply.value).trim().to_owned();
        if !title.is_empty() {
            return Some(title);
        }
    }
    if let Ok(Ok(reply)) = conn
        .get_property(false, win, AtomEnum::WM_NAME, AtomEnum::STRING, 0, 256)
        .map(|c| c.reply())
        && !reply.value.is_empty()
    {
        let title = String::from_utf8_lossy(&reply.value).trim().to_owned();
        if !title.is_empty() {
            return Some(title);
        }
    }
    None
}

fn intern_atom<C: Connection>(conn: &C, name: &[u8]) -> Result<u32, EmumbleError> {
    let reply = conn
        .intern_atom(false, name)
        .map_err(|e| MediaError::BackendUnavailable(format!("intern_atom error: {e}")))?
        .reply()
        .map_err(|e| MediaError::BackendUnavailable(format!("intern_atom reply: {e}")))?;
    Ok(reply.atom)
}
