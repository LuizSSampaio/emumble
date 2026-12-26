//! Linux X11 XRandR/EWMH + MIT-SHM + XFixes [`ScreenCaptureHal`] implementation.

mod cursor;
mod ewmh;
mod loop_runner;
mod shm;
mod sources;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use emumble_core::error::EmumbleError;
use tokio::sync::mpsc;
use x11rb::protocol::{shm as x11_shm, xfixes};
use x11rb::rust_connection::RustConnection;

use self::cursor::composite_xfixes_cursor;
use self::loop_runner::run_x11_loop;
use self::shm::{X11CaptureError, capture_region_bgra};
use self::sources::{enumerate_x11_sources, query_target_rect, resolve_x11_target};
use crate::capture::convert::raw_bgra_to_thumbnail;
use crate::hal::{ActiveCaptureSession, CaptureSessionEvent, ScreenCaptureHal};
use crate::platform::ScreenCaptureBackendKind;
use crate::platform::linux::X11MitShmConfig;
use crate::traits::{
    CaptureSourceInfo, CapturedVideoFrame, MediaError, PixelFormat, ScreenCaptureConfig,
    ThumbnailPreview, validate_non_empty_id,
};

const THUMB_MAX_W: u32 = 320;
const THUMB_MAX_H: u32 = 180;

/// X11 MIT-SHM [`ScreenCaptureHal`] implementation.
#[derive(Debug, Clone, Default)]
pub struct X11ScreenCaptureHal {
    config: X11MitShmConfig,
}

impl X11ScreenCaptureHal {
    /// Creates a new X11 screen capture HAL with the supplied configuration.
    pub fn new(config: X11MitShmConfig) -> Self {
        Self { config }
    }

    /// Returns the X11 MIT-SHM options.
    pub fn config(&self) -> &X11MitShmConfig {
        &self.config
    }
}

struct X11CaptureSession {
    source_id: String,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl ActiveCaptureSession for X11CaptureSession {
    fn source_id(&self) -> &str {
        &self.source_id
    }
}

impl Drop for X11CaptureSession {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl ScreenCaptureHal for X11ScreenCaptureHal {
    fn backend_kind(&self) -> ScreenCaptureBackendKind {
        ScreenCaptureBackendKind::X11MitShm
    }

    fn enumerate_sources(&self) -> Result<Vec<CaptureSourceInfo>, EmumbleError> {
        let (conn, screen_idx) = connect_x11()?;
        enumerate_x11_sources(&conn, screen_idx, self.config.use_xrandr)
    }

    #[cfg(target_os = "linux")]
    fn grab_thumbnail(&self, source_id: &str) -> Result<Option<ThumbnailPreview>, EmumbleError> {
        validate_non_empty_id("source_id", source_id)?;
        let (conn, screen_idx) = connect_x11()?;
        let target = resolve_x11_target(&conn, screen_idx, source_id, self.config.use_xrandr)?;
        let Some(rect) = query_target_rect(&conn, screen_idx, &target)? else {
            return Ok(None);
        };

        let mut shm_enabled = probe_shm(&conn);
        let xfixes_enabled =
            self.config.include_cursor && self.config.use_xfixes && probe_xfixes(&conn);
        let mut shm_slot = None;

        let res = capture_region_bgra(&conn, rect, &mut shm_slot, &mut shm_enabled);
        if let Some(seg) = shm_slot.take() {
            seg.detach(&conn);
        }

        let mut bgra = match res {
            Ok(bytes) => bytes,
            Err(X11CaptureError::GeometryMismatch) => return Ok(None),
            Err(X11CaptureError::Fatal(msg)) => {
                return Err(MediaError::BackendUnavailable(msg).into());
            }
        };

        if xfixes_enabled {
            composite_xfixes_cursor(
                &conn,
                (rect.x, rect.y),
                u32::from(rect.width),
                u32::from(rect.height),
                &mut bgra,
            );
        }
        let stride = PixelFormat::Bgra8.min_row_stride(u32::from(rect.width))?;
        let preview = raw_bgra_to_thumbnail(
            &bgra,
            u32::from(rect.width),
            u32::from(rect.height),
            stride,
            THUMB_MAX_W,
            THUMB_MAX_H,
        )?;
        Ok(Some(preview))
    }

    #[cfg(target_os = "linux")]
    fn start_session(
        &self,
        config: &ScreenCaptureConfig,
        frame_tx: mpsc::Sender<CapturedVideoFrame>,
        event_tx: mpsc::Sender<CaptureSessionEvent>,
    ) -> Result<Box<dyn ActiveCaptureSession>, EmumbleError> {
        config.validate()?;
        let (conn, screen_idx) = connect_x11()?;
        let target =
            resolve_x11_target(&conn, screen_idx, &config.source_id, self.config.use_xrandr)?;
        let shm_enabled = probe_shm(&conn);
        let xfixes_enabled = config.include_cursor
            && self.config.include_cursor
            && self.config.use_xfixes
            && probe_xfixes(&conn);

        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let source_id = config.source_id.clone();
        let target_fps = config.target_fps;
        let include_cursor = config.include_cursor && self.config.include_cursor;

        let thread = std::thread::Builder::new()
            .name("emumble-x11-capture".to_owned())
            .spawn(move || {
                run_x11_loop(
                    conn,
                    screen_idx,
                    target,
                    source_id,
                    target_fps,
                    include_cursor,
                    shm_enabled,
                    xfixes_enabled,
                    frame_tx,
                    event_tx,
                    stop_flag,
                );
            })
            .map_err(|err| {
                MediaError::BackendUnavailable(format!("failed to spawn x11 capture thread: {err}"))
            })?;

        Ok(Box::new(X11CaptureSession {
            source_id: config.source_id.clone(),
            stop,
            thread: Some(thread),
        }))
    }
}

fn connect_x11() -> Result<(RustConnection, usize), EmumbleError> {
    x11rb::connect(None).map_err(|err| {
        MediaError::BackendUnavailable(format!("failed to connect to x11 display: {err}")).into()
    })
}

fn probe_shm(conn: &RustConnection) -> bool {
    x11_shm::query_version(conn)
        .map(|c| c.reply())
        .is_ok_and(|r| r.is_ok())
}

fn probe_xfixes(conn: &RustConnection) -> bool {
    xfixes::query_version(conn, 4, 0)
        .map(|c| c.reply())
        .is_ok_and(|r| r.is_ok())
}
