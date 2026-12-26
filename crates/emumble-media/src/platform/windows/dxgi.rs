//! Windows DXGI Desktop Duplication [`ScreenCaptureHal`] implementation.

mod cursor;
mod device;
mod duplication;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc as std_mpsc};
use std::thread::JoinHandle;
use std::time::Duration;

use emumble_core::error::EmumbleError;
use tokio::sync::mpsc;
use tracing::{debug, warn};

use self::device::{ComApartmentGuard, enumerate_dxgi_monitors, parse_dxgi_source_id};
use self::duplication::{DxgiAcquireOutcome, DxgiDuplicator};
use crate::capture::convert::raw_bgra_to_thumbnail;
use crate::hal::{ActiveCaptureSession, CaptureSessionEvent, ScreenCaptureHal};
use crate::platform::ScreenCaptureBackendKind;
use crate::platform::windows::DxgiDuplicationConfig;
use crate::traits::{
    CaptureSourceInfo, CapturedVideoFrame, MediaError, PixelFormat, ScreenCaptureConfig,
    ThumbnailPreview, VideoFrameMeta, validate_non_empty_id,
};

const THUMB_MAX_W: u32 = 320;
const THUMB_MAX_H: u32 = 180;
const MAX_ACCESS_LOST_RETRIES: usize = 8;

/// DXGI Desktop Duplication [`ScreenCaptureHal`] implementation.
#[derive(Debug, Clone, Default)]
pub struct DxgiScreenCaptureHal {
    config: DxgiDuplicationConfig,
}

impl DxgiScreenCaptureHal {
    /// Creates a new DXGI Desktop Duplication HAL.
    pub fn new(config: DxgiDuplicationConfig) -> Self {
        Self { config }
    }

    /// Returns the DXGI Desktop Duplication configuration.
    pub fn config(&self) -> &DxgiDuplicationConfig {
        &self.config
    }
}

struct DxgiCaptureSession {
    source_id: String,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl ActiveCaptureSession for DxgiCaptureSession {
    fn source_id(&self) -> &str {
        &self.source_id
    }
}

impl Drop for DxgiCaptureSession {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl ScreenCaptureHal for DxgiScreenCaptureHal {
    fn backend_kind(&self) -> ScreenCaptureBackendKind {
        ScreenCaptureBackendKind::DxgiDesktopDuplication
    }

    fn enumerate_sources(&self) -> Result<Vec<CaptureSourceInfo>, EmumbleError> {
        enumerate_dxgi_monitors()
    }

    fn grab_thumbnail(&self, source_id: &str) -> Result<Option<ThumbnailPreview>, EmumbleError> {
        validate_non_empty_id("source_id", source_id)?;
        let (adapter_idx, output_idx) = parse_dxgi_source_id(source_id)?;
        let _com = ComApartmentGuard::init_mta()?;
        let mut dupl = DxgiDuplicator::open(adapter_idx, output_idx)?;
        for _ in 0..8 {
            match dupl.acquire_frame(100, self.config.include_cursor)? {
                DxgiAcquireOutcome::Frame {
                    bgra,
                    width,
                    height,
                } => {
                    let stride = PixelFormat::Bgra8.min_row_stride(width)?;
                    let preview = raw_bgra_to_thumbnail(
                        &bgra,
                        width,
                        height,
                        stride,
                        THUMB_MAX_W,
                        THUMB_MAX_H,
                    )?;
                    return Ok(Some(preview));
                }
                DxgiAcquireOutcome::Timeout => continue,
                DxgiAcquireOutcome::AccessLost => return Ok(None),
            }
        }
        Ok(None)
    }

    fn start_session(
        &self,
        config: &ScreenCaptureConfig,
        frame_tx: mpsc::Sender<CapturedVideoFrame>,
        event_tx: mpsc::Sender<CaptureSessionEvent>,
    ) -> Result<Box<dyn ActiveCaptureSession>, EmumbleError> {
        config.validate()?;
        let (adapter_idx, output_idx) = parse_dxgi_source_id(&config.source_id)?;
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let (ready_tx, ready_rx) = std_mpsc::sync_channel::<Result<(), EmumbleError>>(1);
        let dxgi_cfg = self.config;
        let source_id = config.source_id.clone();
        let target_fps = config.target_fps;
        let include_cursor = config.include_cursor && dxgi_cfg.include_cursor;

        let thread = std::thread::Builder::new()
            .name("emumble-dxgi-capture".to_owned())
            .spawn(move || {
                run_dxgi_worker(
                    adapter_idx,
                    output_idx,
                    source_id,
                    target_fps,
                    include_cursor,
                    dxgi_cfg,
                    frame_tx,
                    event_tx,
                    stop_flag,
                    ready_tx,
                );
            })
            .map_err(|err| {
                MediaError::BackendUnavailable(format!("failed to spawn dxgi worker: {err}"))
            })?;

        match ready_rx.recv() {
            Ok(Ok(())) => Ok(Box::new(DxgiCaptureSession {
                source_id: config.source_id.clone(),
                stop,
                thread: Some(thread),
            })),
            Ok(Err(err)) => {
                stop.store(true, Ordering::Release);
                let _ = thread.join();
                Err(err)
            }
            Err(_) => {
                let _ = thread.join();
                Err(MediaError::BackendUnavailable(
                    "dxgi capture worker exited during startup".to_owned(),
                )
                .into())
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_dxgi_worker(
    adapter_idx: u32,
    output_idx: u32,
    source_id: String,
    target_fps: u32,
    include_cursor: bool,
    dxgi_cfg: DxgiDuplicationConfig,
    frame_tx: mpsc::Sender<CapturedVideoFrame>,
    event_tx: mpsc::Sender<CaptureSessionEvent>,
    stop: Arc<AtomicBool>,
    ready_tx: std_mpsc::SyncSender<Result<(), EmumbleError>>,
) {
    let _com = match ComApartmentGuard::init_mta() {
        Ok(guard) => guard,
        Err(err) => {
            let _ = ready_tx.send(Err(err));
            return;
        }
    };
    let mut dupl = match DxgiDuplicator::open(adapter_idx, output_idx) {
        Ok(d) => d,
        Err(err) => {
            let _ = ready_tx.send(Err(err));
            return;
        }
    };
    if ready_tx.send(Ok(())).is_err() {
        return;
    }

    let timeout_ms = (1000 / target_fps.max(1)).clamp(4, 100);
    let mut last_dims: Option<(u32, u32)> = None;
    let mut last_frame: Option<CapturedVideoFrame> = None;

    while !stop.load(Ordering::Acquire) {
        match dupl.acquire_frame(timeout_ms, include_cursor) {
            Ok(DxgiAcquireOutcome::Frame {
                bgra,
                width,
                height,
            }) => {
                let dims = (width, height);
                if last_dims != Some(dims) {
                    last_dims = Some(dims);
                    let _ = event_tx.try_send(CaptureSessionEvent::Resized { width, height });
                }
                if let Ok(stride) = PixelFormat::Bgra8.min_row_stride(width)
                    && let Ok(meta) =
                        VideoFrameMeta::new(width, height, stride, PixelFormat::Bgra8, 0)
                    && let Ok(frame) =
                        CapturedVideoFrame::new(meta, Arc::from(bgra), include_cursor, &source_id)
                {
                    last_frame = Some(frame.clone());
                    let _ = frame_tx.try_send(frame);
                }
            }
            Ok(DxgiAcquireOutcome::Timeout) => {
                if dxgi_cfg.re_pace_last_frame_on_timeout
                    && let Some(cached) = &last_frame
                {
                    let _ = frame_tx.try_send(cached.clone());
                }
            }
            Ok(DxgiAcquireOutcome::AccessLost) => {
                let _ = event_tx.try_send(CaptureSessionEvent::AccessLost {
                    reason: "DXGI desktop duplication access lost".to_owned(),
                });
                if !dxgi_cfg.auto_recover_on_access_lost {
                    break;
                }
                if !recover_duplication(&mut dupl, &last_frame, &frame_tx, &stop) {
                    let _ = event_tx.try_send(CaptureSessionEvent::Error {
                        reason: "DXGI duplication recovery exhausted".to_owned(),
                    });
                    break;
                }
            }
            Err(err) => {
                warn!(error = %err, "dxgi capture error");
                let _ = event_tx.try_send(CaptureSessionEvent::Error {
                    reason: err.to_string(),
                });
                break;
            }
        }
    }
}

fn recover_duplication(
    dupl: &mut DxgiDuplicator,
    last_frame: &Option<CapturedVideoFrame>,
    frame_tx: &mpsc::Sender<CapturedVideoFrame>,
    stop: &AtomicBool,
) -> bool {
    for attempt in 1..=MAX_ACCESS_LOST_RETRIES {
        if stop.load(Ordering::Acquire) {
            return false;
        }
        if let Some(cached) = last_frame {
            let _ = frame_tx.try_send(cached.clone());
        }
        std::thread::sleep(Duration::from_millis((50 * attempt as u64).min(400)));
        match dupl.recreate() {
            Ok(()) => {
                debug!(attempt, "dxgi desktop duplication recovered");
                return true;
            }
            Err(err) => {
                debug!(attempt, error = %err, "dxgi duplication recreate retry failed");
            }
        }
    }
    false
}
