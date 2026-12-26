//! Windows Graphics Capture monitor and visible non-cloaked HWND enumeration.

use emumble_core::error::EmumbleError;

#[cfg(target_os = "windows")]
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
};
#[cfg(target_os = "windows")]
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowRect, GetWindowTextW, IsIconic, IsWindowVisible,
};
#[cfg(target_os = "windows")]
use windows::core::BOOL;

use crate::traits::{CaptureSourceInfo, CaptureSourceKind, MediaError};

const WGC_MONITOR_PREFIX: &str = "wgc-monitor:";
const WGC_WINDOW_PREFIX: &str = "wgc-window:";

/// Resolved Win32 target handle for Windows Graphics Capture stored as a `Send` integer handle.
#[cfg(target_os = "windows")]
#[derive(Debug, Clone, Copy)]
pub enum WgcTarget {
    Monitor(isize),
    Window(isize),
}

#[cfg(target_os = "windows")]
impl WgcTarget {
    /// Reconstructs the Win32 `HMONITOR` if this target is a monitor.
    pub fn as_hmonitor(self) -> Option<HMONITOR> {
        match self {
            Self::Monitor(raw) => Some(HMONITOR(raw as *mut core::ffi::c_void)),
            Self::Window(_) => None,
        }
    }

    /// Reconstructs the Win32 `HWND` if this target is a window.
    pub fn as_hwnd(self) -> Option<HWND> {
        match self {
            Self::Window(raw) => Some(HWND(raw as *mut core::ffi::c_void)),
            Self::Monitor(_) => None,
        }
    }
}

/// Parses a `wgc-monitor:<ptr>` or `wgc-window:<ptr>` identifier into a [`WgcTarget`].
#[cfg(target_os = "windows")]
pub fn resolve_wgc_target(source_id: &str) -> Result<WgcTarget, EmumbleError> {
    if let Some(rest) = source_id.strip_prefix(WGC_MONITOR_PREFIX) {
        let raw: usize = rest
            .parse()
            .map_err(|_| MediaError::SourceNotFound(source_id.to_owned()))?;
        if raw == 0 {
            return Err(MediaError::SourceNotFound(source_id.to_owned()).into());
        }
        return Ok(WgcTarget::Monitor(raw as isize));
    }
    if let Some(rest) = source_id.strip_prefix(WGC_WINDOW_PREFIX) {
        let raw: usize = rest
            .parse()
            .map_err(|_| MediaError::SourceNotFound(source_id.to_owned()))?;
        if raw == 0 {
            return Err(MediaError::SourceNotFound(source_id.to_owned()).into());
        }
        return Ok(WgcTarget::Window(raw as isize));
    }
    Err(MediaError::SourceNotFound(source_id.to_owned()).into())
}

/// Enumerates monitors and visible non-cloaked top-level application windows.
#[cfg(target_os = "windows")]
pub fn enumerate_wgc_sources() -> Result<Vec<CaptureSourceInfo>, EmumbleError> {
    let mut sources = Vec::new();
    // SAFETY: `EnumDisplayMonitors` invokes our callback synchronously for each monitor.
    let _ = unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(monitor_enum_proc),
            LPARAM(&mut sources as *mut Vec<CaptureSourceInfo> as isize),
        )
    };
    // SAFETY: `EnumWindows` invokes our callback synchronously for each top-level window.
    let _ = unsafe {
        EnumWindows(
            Some(window_enum_proc),
            LPARAM(&mut sources as *mut Vec<CaptureSourceInfo> as isize),
        )
    };
    Ok(sources)
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn monitor_enum_proc(
    hmon: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    // SAFETY: `lparam` points to the `Vec<CaptureSourceInfo>` alive on the stack.
    let sources = unsafe { &mut *(lparam.0 as *mut Vec<CaptureSourceInfo>) };
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: `info` is properly initialized with `cbSize`.
    if unsafe { GetMonitorInfoW(hmon, &mut info) }.as_bool() {
        let w = (info.rcMonitor.right - info.rcMonitor.left).max(1) as u32;
        let h = (info.rcMonitor.bottom - info.rcMonitor.top).max(1) as u32;
        sources.push(CaptureSourceInfo {
            id: format!("{WGC_MONITOR_PREFIX}{}", hmon.0 as usize),
            title: format!("Display ({w}x{h})"),
            kind: CaptureSourceKind::Monitor,
            width: w,
            height: h,
        });
    }
    BOOL(1)
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn window_enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: `IsWindowVisible` / `IsIconic` / `DwmGetWindowAttribute` are safe for valid HWNDs.
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return BOOL(1);
        }
        let mut cloaked: u32 = 0;
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&mut cloaked as *mut u32).cast(),
            std::mem::size_of::<u32>() as u32,
        )
        .is_ok()
            && cloaked != 0
        {
            return BOOL(1);
        }

        let mut buf = [0u16; 256];
        let len = GetWindowTextW(hwnd, &mut buf);
        if len <= 0 {
            return BOOL(1);
        }
        let title = String::from_utf16_lossy(&buf[..len as usize])
            .trim()
            .to_owned();
        if title.is_empty() {
            return BOOL(1);
        }

        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_err() {
            return BOOL(1);
        }
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        if w <= 1 || h <= 1 {
            return BOOL(1);
        }

        let sources = &mut *(lparam.0 as *mut Vec<CaptureSourceInfo>);
        sources.push(CaptureSourceInfo {
            id: format!("{WGC_WINDOW_PREFIX}{}", hwnd.0 as usize),
            title,
            kind: CaptureSourceKind::Window,
            width: w as u32,
            height: h as u32,
        });
    }
    BOOL(1)
}
