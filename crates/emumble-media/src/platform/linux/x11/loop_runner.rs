//! X11 periodic capture loop handling geometry changes and BadMatch recovery.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use tokio::sync::mpsc;
use tracing::{debug, warn};
use x11rb::rust_connection::RustConnection;

use super::cursor::composite_xfixes_cursor;
use super::shm::{ShmSegment, X11CaptureError, capture_region_bgra};
use super::sources::{ResolvedX11Target, query_target_rect};
use crate::hal::CaptureSessionEvent;
use crate::traits::{CapturedVideoFrame, PixelFormat, VideoFrameMeta};

#[allow(clippy::too_many_arguments)]
#[cfg(target_os = "linux")]
pub(super) fn run_x11_loop(
    conn: RustConnection,
    screen_idx: usize,
    target: ResolvedX11Target,
    source_id: String,
    target_fps: u32,
    include_cursor: bool,
    mut shm_enabled: bool,
    xfixes_enabled: bool,
    frame_tx: mpsc::Sender<CapturedVideoFrame>,
    event_tx: mpsc::Sender<CaptureSessionEvent>,
    stop: Arc<AtomicBool>,
) {
    let interval = Duration::from_nanos(1_000_000_000 / u64::from(target_fps.max(1)));
    let mut shm_slot: Option<ShmSegment> = None;
    let mut last_dims: Option<(u32, u32)> = None;

    while !stop.load(Ordering::Acquire) {
        let tick_start = Instant::now();
        match query_target_rect(&conn, screen_idx, &target) {
            Ok(Some(rect)) => {
                let dims = (u32::from(rect.width), u32::from(rect.height));
                if last_dims != Some(dims) {
                    last_dims = Some(dims);
                    let _ = event_tx.try_send(CaptureSessionEvent::Resized {
                        width: dims.0,
                        height: dims.1,
                    });
                }

                match capture_region_bgra(&conn, rect, &mut shm_slot, &mut shm_enabled) {
                    Ok(mut bgra) => {
                        if xfixes_enabled {
                            composite_xfixes_cursor(
                                &conn,
                                (rect.x, rect.y),
                                dims.0,
                                dims.1,
                                &mut bgra,
                            );
                        }
                        if let Ok(stride) = PixelFormat::Bgra8.min_row_stride(dims.0)
                            && let Ok(meta) =
                                VideoFrameMeta::new(dims.0, dims.1, stride, PixelFormat::Bgra8, 0)
                            && let Ok(frame) = CapturedVideoFrame::new(
                                meta,
                                Arc::from(bgra),
                                include_cursor,
                                &source_id,
                            )
                        {
                            let _ = frame_tx.try_send(frame);
                        }
                    }
                    Err(X11CaptureError::GeometryMismatch) => {
                        debug!("x11 BadMatch geometry mismatch; will re-query next tick");
                    }
                    Err(X11CaptureError::Fatal(reason)) => {
                        warn!(reason = %reason, "x11 capture error");
                        let _ = event_tx.try_send(CaptureSessionEvent::Error { reason });
                        break;
                    }
                }
            }
            Ok(None) => {
                // Window minimized/unmapped or off-screen: skip without aborting session.
            }
            Err(err) => {
                let _ = event_tx.try_send(CaptureSessionEvent::Error {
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
        seg.detach(&conn);
    }
}
