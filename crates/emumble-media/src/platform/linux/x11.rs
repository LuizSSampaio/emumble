//! Linux X11 XRandR/EWMH + MIT-SHM + XFixes [`ScreenCaptureHal`] implementation.

mod shm;
mod sources;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use emumble_core::error::EmumbleError;
use tokio::sync::mpsc;
use tracing::{debug, warn};
use x11rb::connection::Connection;
use x11rb::protocol::{shm as x11_shm, xfixes};
use x11rb::rust_connection::RustConnection;

use self::shm::{ShmSegment, X11CaptureError, capture_region_bgra};
use self::sources::{
    ResolvedX11Target, enumerate_x11_sources, query_target_rect, resolve_x11_target,
};
use crate::capture::convert::raw_bgra_to_thumbnail;
use crate::hal::{ActiveCaptureSession, CaptureSessionEvent, ScreenCaptureHal};
use crate::platform::ScreenCaptureBackendKind;
use crate::platform::linux::X11MitShmConfig;
use crate::platform::session::{
    BgraFrameEmitter, THUMB_MAX_HEIGHT, THUMB_MAX_WIDTH, ThreadedCaptureSession,
    blend_premultiplied_pixel,
};
use crate::traits::{
    CaptureSourceInfo, CapturedVideoFrame, MediaError, PixelFormat, ScreenCaptureConfig,
    ThumbnailPreview, validate_non_empty_id,
};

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
            THUMB_MAX_WIDTH,
            THUMB_MAX_HEIGHT,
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
        let params = X11LoopParams {
            conn,
            screen_idx,
            target,
            source_id: config.source_id.clone(),
            target_fps: config.target_fps,
            include_cursor: config.include_cursor && self.config.include_cursor,
            shm_enabled,
            xfixes_enabled,
            frame_tx,
            event_tx,
            stop: Arc::clone(&stop),
        };

        let thread = std::thread::Builder::new()
            .name("emumble-x11-capture".to_owned())
            .spawn(move || run_x11_loop(params))
            .map_err(|err| {
                MediaError::BackendUnavailable(format!("failed to spawn x11 capture thread: {err}"))
            })?;

        Ok(Box::new(ThreadedCaptureSession::new(
            config.source_id.clone(),
            stop,
            thread,
        )))
    }
}

struct X11LoopParams {
    conn: RustConnection,
    screen_idx: usize,
    target: ResolvedX11Target,
    source_id: String,
    target_fps: u32,
    include_cursor: bool,
    shm_enabled: bool,
    xfixes_enabled: bool,
    frame_tx: mpsc::Sender<CapturedVideoFrame>,
    event_tx: mpsc::Sender<CaptureSessionEvent>,
    stop: Arc<AtomicBool>,
}

#[cfg(target_os = "linux")]
fn run_x11_loop(mut params: X11LoopParams) {
    let interval = Duration::from_nanos(1_000_000_000 / u64::from(params.target_fps.max(1)));
    let mut shm_slot: Option<ShmSegment> = None;
    let mut last_dims: Option<(u32, u32)> = None;

    while !params.stop.load(Ordering::Acquire) {
        let tick_start = Instant::now();
        match query_target_rect(&params.conn, params.screen_idx, &params.target) {
            Ok(Some(rect)) => {
                let dims = (u32::from(rect.width), u32::from(rect.height));
                match capture_region_bgra(
                    &params.conn,
                    rect,
                    &mut shm_slot,
                    &mut params.shm_enabled,
                ) {
                    Ok(mut bgra) => {
                        if params.xfixes_enabled {
                            composite_xfixes_cursor(
                                &params.conn,
                                (rect.x, rect.y),
                                dims.0,
                                dims.1,
                                &mut bgra,
                            );
                        }
                        let mut emitter = BgraFrameEmitter {
                            frame_tx: &params.frame_tx,
                            event_tx: &params.event_tx,
                            source_id: &params.source_id,
                            last_dims: &mut last_dims,
                            cursor_included: params.include_cursor,
                        };
                        let _ = emitter.emit(dims.0, dims.1, bgra, 0);
                    }
                    Err(X11CaptureError::GeometryMismatch) => {
                        debug!("x11 BadMatch geometry mismatch; will re-query next tick");
                    }
                    Err(X11CaptureError::Fatal(reason)) => {
                        warn!(reason = %reason, "x11 capture error");
                        let _ = params
                            .event_tx
                            .try_send(CaptureSessionEvent::Error { reason });
                        break;
                    }
                }
            }
            Ok(None) => {
                // Window minimized/unmapped or off-screen: skip without aborting session.
            }
            Err(err) => {
                let _ = params.event_tx.try_send(CaptureSessionEvent::Error {
                    reason: err.to_string(),
                });
                break;
            }
        }

        let elapsed = tick_start.elapsed();
        if elapsed < interval {
            std::thread::sleep(interval - elapsed);
        }
    }

    if let Some(seg) = shm_slot.take() {
        seg.detach(&params.conn);
    }
}

/// Fetches the current XFixes cursor image and composites it onto `bgra`.
fn composite_xfixes_cursor<C: Connection>(
    conn: &C,
    origin_in_root: (i16, i16),
    width: u32,
    height: u32,
    bgra: &mut [u8],
) {
    let Ok(cookie) = xfixes::get_cursor_image(conn) else {
        return;
    };
    let Ok(cursor) = cookie.reply() else {
        return;
    };

    let cw = usize::from(cursor.width);
    let ch = usize::from(cursor.height);
    if cw == 0 || ch == 0 || cursor.cursor_image.len() < cw * ch {
        return;
    }

    let start_x = i32::from(cursor.x) - i32::from(cursor.xhot) - i32::from(origin_in_root.0);
    let start_y = i32::from(cursor.y) - i32::from(cursor.yhot) - i32::from(origin_in_root.1);
    let frame_w = width as i32;
    let frame_h = height as i32;

    for cy in 0..ch {
        let dy = start_y + cy as i32;
        if dy < 0 || dy >= frame_h {
            continue;
        }
        let row_base = (dy as usize) * (width as usize) * 4;
        for cx in 0..cw {
            let dx = start_x + cx as i32;
            if dx < 0 || dx >= frame_w {
                continue;
            }
            let argb = cursor.cursor_image[cy * cw + cx];
            let a = (argb >> 24) & 0xFF;
            if a == 0 {
                continue;
            }
            let off = row_base + (dx as usize) * 4;
            if off + 4 > bgra.len() {
                continue;
            }
            blend_premultiplied_pixel(
                &mut bgra[off..off + 4],
                argb & 0xFF,
                (argb >> 8) & 0xFF,
                (argb >> 16) & 0xFF,
                a,
            );
        }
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
