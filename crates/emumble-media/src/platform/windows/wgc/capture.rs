//! Windows Graphics Capture (`GraphicsCaptureItem` + `Direct3D11CaptureFramePool`) worker.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc as std_mpsc};
use std::time::Duration;

use emumble_core::error::EmumbleError;
use tokio::sync::mpsc;

use super::apartment::WinRtApartmentGuard;
use super::enum_windows::WgcTarget;
use super::runtime::WgcCaptureRuntime;
use crate::capture::convert::raw_bgra_to_thumbnail;
use crate::hal::CaptureSessionEvent;
use crate::platform::windows::WgcConfig;
use crate::traits::{CapturedVideoFrame, PixelFormat, ThumbnailPreview, VideoFrameMeta};

/// Captures a single `RGBA8` thumbnail using WGC without starting continuous streaming.
#[cfg(target_os = "windows")]
pub fn grab_wgc_thumbnail(
    target: WgcTarget,
    wgc_cfg: WgcConfig,
    max_w: u32,
    max_h: u32,
) -> Result<Option<ThumbnailPreview>, EmumbleError> {
    let _winrt = WinRtApartmentGuard::init_mta()?;
    let mut ctx = WgcCaptureRuntime::open(target, wgc_cfg, wgc_cfg.include_cursor)?;
    let deadline = std::time::Instant::now() + Duration::from_millis(1500);
    while std::time::Instant::now() < deadline {
        if ctx.item_closed.load(Ordering::Acquire) {
            return Ok(None);
        }
        if let Some((w, h, bgra)) = ctx.try_read_frame()? {
            let stride = PixelFormat::Bgra8.min_row_stride(w)?;
            let preview = raw_bgra_to_thumbnail(&bgra, w, h, stride, max_w, max_h)?;
            return Ok(Some(preview));
        }
        ctx.signal.wait_timeout(Duration::from_millis(50));
    }
    Ok(None)
}

/// Runs the continuous WGC capture worker loop on the current OS thread.
#[allow(clippy::too_many_arguments)]
#[cfg(target_os = "windows")]
pub fn run_wgc_worker(
    target: WgcTarget,
    source_id: String,
    target_fps: u32,
    include_cursor: bool,
    wgc_cfg: WgcConfig,
    frame_tx: mpsc::Sender<CapturedVideoFrame>,
    event_tx: mpsc::Sender<CaptureSessionEvent>,
    stop: Arc<AtomicBool>,
    ready_tx: std_mpsc::SyncSender<Result<(), EmumbleError>>,
) {
    let _winrt = match WinRtApartmentGuard::init_mta() {
        Ok(g) => g,
        Err(e) => {
            let _ = ready_tx.send(Err(e));
            return;
        }
    };
    let mut runtime = match WgcCaptureRuntime::open(target, wgc_cfg, include_cursor) {
        Ok(rt) => rt,
        Err(e) => {
            let _ = ready_tx.send(Err(e));
            return;
        }
    };
    let mut last_dims = (
        runtime.pool_size.Width.max(1) as u32,
        runtime.pool_size.Height.max(1) as u32,
    );
    let _ = event_tx.try_send(CaptureSessionEvent::Resized {
        width: last_dims.0,
        height: last_dims.1,
    });
    if ready_tx.send(Ok(())).is_err() {
        return;
    }

    let wait_dur = Duration::from_millis((1000 / target_fps.max(1)).clamp(5, 50) as u64);
    while !stop.load(Ordering::Acquire) {
        if runtime.item_closed.load(Ordering::Acquire) {
            let _ = event_tx.try_send(CaptureSessionEvent::Closed {
                reason: "WGC target closed".to_owned(),
            });
            break;
        }
        match runtime.try_read_frame() {
            Ok(Some((w, h, bgra))) => {
                if last_dims != (w, h) {
                    last_dims = (w, h);
                    let _ = event_tx.try_send(CaptureSessionEvent::Resized {
                        width: w,
                        height: h,
                    });
                }
                if let Ok(stride) = PixelFormat::Bgra8.min_row_stride(w)
                    && let Ok(meta) = VideoFrameMeta::new(w, h, stride, PixelFormat::Bgra8, 0)
                    && let Ok(frame) =
                        CapturedVideoFrame::new(meta, Arc::from(bgra), include_cursor, &source_id)
                {
                    let _ = frame_tx.try_send(frame);
                }
            }
            Ok(None) => {
                runtime.signal.wait_timeout(wait_dur);
            }
            Err(err) => {
                let _ = event_tx.try_send(CaptureSessionEvent::Error {
                    reason: err.to_string(),
                });
                break;
            }
        }
    }
}
