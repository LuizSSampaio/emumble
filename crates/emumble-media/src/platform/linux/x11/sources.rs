//! X11 monitor (XRandR) and EWMH (`_NET_CLIENT_LIST`, `_NET_WM_NAME`) source enumeration.

use emumble_core::error::EmumbleError;
use x11rb::connection::Connection;
use x11rb::protocol::randr;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, MapState};

use crate::traits::{CaptureSourceInfo, CaptureSourceKind, MediaError};

const MONITOR_PREFIX: &str = "x11-monitor:";
const WINDOW_PREFIX: &str = "x11-window:";

/// Resolved X11 capture target coordinates or window handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedX11Target {
    Monitor {
        output_id: Option<u32>,
        x: i16,
        y: i16,
        width: u16,
        height: u16,
    },
    Window {
        window: u32,
    },
}

/// Resolved X11 capture rectangle in root window space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct X11CaptureRect {
    pub drawable: u32,
    pub x: i16,
    pub y: i16,
    pub width: u16,
    pub height: u16,
}

/// Enumerates active XRandR monitors (or root fallback) and viewable top-level windows.
pub fn enumerate_x11_sources<C: Connection>(
    conn: &C,
    screen_idx: usize,
    use_xrandr: bool,
) -> Result<Vec<CaptureSourceInfo>, EmumbleError> {
    let screen = &conn.setup().roots[screen_idx];
    let root = screen.root;
    let mut sources = Vec::new();

    if use_xrandr && let Ok(monitors) = enumerate_randr_monitors(conn, root) {
        sources.extend(monitors);
    }
    if sources.is_empty() {
        sources.push(CaptureSourceInfo {
            id: format!("{MONITOR_PREFIX}root"),
            title: "X11 Primary Display".to_owned(),
            kind: CaptureSourceKind::Monitor,
            width: u32::from(screen.width_in_pixels.max(1)),
            height: u32::from(screen.height_in_pixels.max(1)),
        });
    }

    if let Ok(windows) = enumerate_ewmh_windows(conn, root) {
        sources.extend(windows);
    }
    Ok(sources)
}

/// Resolves a `source_id` (`x11-monitor:...` or `x11-window:<id>`) against the X server.
pub fn resolve_x11_target<C: Connection>(
    conn: &C,
    screen_idx: usize,
    source_id: &str,
    use_xrandr: bool,
) -> Result<ResolvedX11Target, EmumbleError> {
    let screen = &conn.setup().roots[screen_idx];
    let root = screen.root;

    if let Some(rest) = source_id.strip_prefix(MONITOR_PREFIX) {
        if rest == "root" {
            return Ok(ResolvedX11Target::Monitor {
                output_id: None,
                x: 0,
                y: 0,
                width: screen.width_in_pixels,
                height: screen.height_in_pixels,
            });
        }
        let target_id: u32 = rest
            .parse()
            .map_err(|_| MediaError::SourceNotFound(source_id.to_owned()))?;
        if use_xrandr && let Ok(rect) = lookup_randr_output_rect(conn, root, target_id) {
            return Ok(ResolvedX11Target::Monitor {
                output_id: Some(target_id),
                x: rect.0,
                y: rect.1,
                width: rect.2,
                height: rect.3,
            });
        }
        return Err(MediaError::SourceNotFound(source_id.to_owned()).into());
    }

    if let Some(rest) = source_id.strip_prefix(WINDOW_PREFIX) {
        let win: u32 = rest
            .parse()
            .map_err(|_| MediaError::SourceNotFound(source_id.to_owned()))?;
        let _ = conn
            .get_geometry(win)
            .map_err(|e| MediaError::BackendUnavailable(format!("x11 get_geometry failed: {e}")))?
            .reply()
            .map_err(|_| MediaError::SourceNotFound(source_id.to_owned()))?;
        return Ok(ResolvedX11Target::Window { window: win });
    }

    Err(MediaError::SourceNotFound(source_id.to_owned()).into())
}

/// Queries the current clamped root-relative capture rectangle for `target`.
///
/// Returns `Ok(None)` when a window is minimized, unmapped, zero-sized, or fully off-screen.
pub fn query_target_rect<C: Connection>(
    conn: &C,
    screen_idx: usize,
    target: &ResolvedX11Target,
) -> Result<Option<X11CaptureRect>, EmumbleError> {
    let screen = &conn.setup().roots[screen_idx];
    let root = screen.root;
    let root_w = i32::from(screen.width_in_pixels);
    let root_h = i32::from(screen.height_in_pixels);

    match *target {
        ResolvedX11Target::Monitor {
            output_id,
            x,
            y,
            width,
            height,
        } => {
            let (mx, my, mw, mh) = if let Some(id) = output_id
                && let Ok(rect) = lookup_randr_output_rect(conn, root, id)
            {
                rect
            } else {
                (x, y, width, height)
            };
            Ok(clamp_to_root(
                i32::from(mx),
                i32::from(my),
                i32::from(mw),
                i32::from(mh),
                root_w,
                root_h,
            )
            .map(|(cx, cy, cw, ch)| X11CaptureRect {
                drawable: root,
                x: cx,
                y: cy,
                width: cw,
                height: ch,
            }))
        }
        ResolvedX11Target::Window { window } => {
            let attrs = match conn.get_window_attributes(window).map(|c| c.reply()) {
                Ok(Ok(a)) => a,
                _ => return Ok(None),
            };
            if attrs.map_state != MapState::VIEWABLE {
                return Ok(None);
            }
            let geom = match conn.get_geometry(window).map(|c| c.reply()) {
                Ok(Ok(g)) => g,
                _ => return Ok(None),
            };
            if geom.width == 0 || geom.height == 0 {
                return Ok(None);
            }
            let coords = match conn
                .translate_coordinates(window, root, 0, 0)
                .map(|c| c.reply())
            {
                Ok(Ok(c)) => c,
                _ => return Ok(None),
            };
            let clamped = clamp_to_root(
                i32::from(coords.dst_x),
                i32::from(coords.dst_y),
                i32::from(geom.width),
                i32::from(geom.height),
                root_w,
                root_h,
            );
            Ok(clamped.map(|(cx, cy, cw, ch)| X11CaptureRect {
                drawable: root,
                x: cx,
                y: cy,
                width: cw,
                height: ch,
            }))
        }
    }
}

fn clamp_to_root(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    root_w: i32,
    root_h: i32,
) -> Option<(i16, i16, u16, u16)> {
    let x0 = x.max(0);
    let y0 = y.max(0);
    let x1 = x.saturating_add(w).min(root_w);
    let y1 = y.saturating_add(h).min(root_h);
    let cw = x1 - x0;
    let ch = y1 - y0;
    if cw <= 0 || ch <= 0 {
        return None;
    }
    Some((
        i16::try_from(x0).ok()?,
        i16::try_from(y0).ok()?,
        u16::try_from(cw).ok()?,
        u16::try_from(ch).ok()?,
    ))
}

fn enumerate_randr_monitors<C: Connection>(
    conn: &C,
    root: u32,
) -> Result<Vec<CaptureSourceInfo>, EmumbleError> {
    let res = randr::get_screen_resources_current(conn, root)
        .map_err(|e| MediaError::BackendUnavailable(format!("xrandr resources failed: {e}")))?
        .reply()
        .map_err(|e| MediaError::BackendUnavailable(format!("xrandr reply failed: {e}")))?;

    let mut out = Vec::new();
    for &output in &res.outputs {
        let Ok(info_cookie) = randr::get_output_info(conn, output, res.config_timestamp) else {
            continue;
        };
        let Ok(info) = info_cookie.reply() else {
            continue;
        };
        if info.crtc == 0 || info.connection != randr::Connection::CONNECTED {
            continue;
        }
        let Ok(crtc_cookie) = randr::get_crtc_info(conn, info.crtc, res.config_timestamp) else {
            continue;
        };
        let Ok(crtc) = crtc_cookie.reply() else {
            continue;
        };
        if crtc.width == 0 || crtc.height == 0 {
            continue;
        }
        let name = String::from_utf8_lossy(&info.name).trim().to_owned();
        let title = if name.is_empty() {
            format!("Display {output}")
        } else {
            format!("{name} ({}x{})", crtc.width, crtc.height)
        };
        out.push(CaptureSourceInfo {
            id: format!("{MONITOR_PREFIX}{output}"),
            title,
            kind: CaptureSourceKind::Monitor,
            width: u32::from(crtc.width),
            height: u32::from(crtc.height),
        });
    }
    Ok(out)
}

fn lookup_randr_output_rect<C: Connection>(
    conn: &C,
    root: u32,
    output_id: u32,
) -> Result<(i16, i16, u16, u16), EmumbleError> {
    let res = randr::get_screen_resources_current(conn, root)
        .map_err(|e| MediaError::BackendUnavailable(format!("xrandr error: {e}")))?
        .reply()
        .map_err(|e| MediaError::BackendUnavailable(format!("xrandr error: {e}")))?;
    let info = randr::get_output_info(conn, output_id, res.config_timestamp)
        .map_err(|e| MediaError::BackendUnavailable(format!("xrandr output error: {e}")))?
        .reply()
        .map_err(|e| MediaError::BackendUnavailable(format!("xrandr output error: {e}")))?;
    if info.crtc == 0 {
        return Err(MediaError::SourceNotFound(format!("{MONITOR_PREFIX}{output_id}")).into());
    }
    let crtc = randr::get_crtc_info(conn, info.crtc, res.config_timestamp)
        .map_err(|e| MediaError::BackendUnavailable(format!("xrandr crtc error: {e}")))?
        .reply()
        .map_err(|e| MediaError::BackendUnavailable(format!("xrandr crtc error: {e}")))?;
    Ok((crtc.x, crtc.y, crtc.width, crtc.height))
}

fn enumerate_ewmh_windows<C: Connection>(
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
