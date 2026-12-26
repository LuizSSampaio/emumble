//! Windows Graphics Capture (WGC) [`ScreenCaptureHal`] implementation.

mod apartment;
mod capture;
mod enum_windows;
mod runtime;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc as std_mpsc};
use std::thread::JoinHandle;

use emumble_core::error::EmumbleError;
use tokio::sync::mpsc;

#[cfg(target_os = "windows")]
use windows::Graphics::Capture::GraphicsCaptureSession;

use self::capture::{grab_wgc_thumbnail, run_wgc_worker};
use self::enum_windows::{enumerate_wgc_sources, resolve_wgc_target};
use crate::hal::{ActiveCaptureSession, CaptureSessionEvent, ScreenCaptureHal};
use crate::platform::ScreenCaptureBackendKind;
use crate::platform::windows::WgcConfig;
use crate::traits::{
    CaptureSourceInfo, CapturedVideoFrame, MediaError, ScreenCaptureConfig, ThumbnailPreview,
    validate_non_empty_id,
};

const THUMB_MAX_W: u32 = 320;
const THUMB_MAX_H: u32 = 180;

/// Windows Graphics Capture [`ScreenCaptureHal`] implementation.
#[derive(Debug, Clone, Default)]
pub struct WgcScreenCaptureHal {
    config: WgcConfig,
}

impl WgcScreenCaptureHal {
    /// Creates a new Windows Graphics Capture HAL.
    pub fn new(config: WgcConfig) -> Self {
        Self { config }
    }

    /// Returns the WGC configuration.
    pub fn config(&self) -> &WgcConfig {
        &self.config
    }
}

struct WgcCaptureSession {
    source_id: String,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl ActiveCaptureSession for WgcCaptureSession {
    fn source_id(&self) -> &str {
        &self.source_id
    }
}

impl Drop for WgcCaptureSession {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl ScreenCaptureHal for WgcScreenCaptureHal {
    fn backend_kind(&self) -> ScreenCaptureBackendKind {
        ScreenCaptureBackendKind::WindowsGraphicsCapture
    }

    fn enumerate_sources(&self) -> Result<Vec<CaptureSourceInfo>, EmumbleError> {
        ensure_wgc_supported()?;
        enumerate_wgc_sources()
    }

    fn grab_thumbnail(&self, source_id: &str) -> Result<Option<ThumbnailPreview>, EmumbleError> {
        validate_non_empty_id("source_id", source_id)?;
        ensure_wgc_supported()?;
        let target = resolve_wgc_target(source_id)?;
        grab_wgc_thumbnail(target, self.config, THUMB_MAX_W, THUMB_MAX_H)
    }

    fn start_session(
        &self,
        config: &ScreenCaptureConfig,
        frame_tx: mpsc::Sender<CapturedVideoFrame>,
        event_tx: mpsc::Sender<CaptureSessionEvent>,
    ) -> Result<Box<dyn ActiveCaptureSession>, EmumbleError> {
        config.validate()?;
        ensure_wgc_supported()?;
        let target = resolve_wgc_target(&config.source_id)?;

        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let (ready_tx, ready_rx) = std_mpsc::sync_channel::<Result<(), EmumbleError>>(1);
        let mut wgc_cfg = self.config;
        let source_id = config.source_id.clone();
        let target_fps = config.target_fps;
        let include_cursor = config.include_cursor && wgc_cfg.include_cursor;
        wgc_cfg.include_cursor = include_cursor;

        let thread = std::thread::Builder::new()
            .name("emumble-wgc-capture".to_owned())
            .spawn(move || {
                run_wgc_worker(
                    target,
                    source_id,
                    target_fps,
                    include_cursor,
                    wgc_cfg,
                    frame_tx,
                    event_tx,
                    stop_flag,
                    ready_tx,
                );
            })
            .map_err(|err| {
                MediaError::BackendUnavailable(format!("failed to spawn wgc worker: {err}"))
            })?;

        match ready_rx.recv() {
            Ok(Ok(())) => Ok(Box::new(WgcCaptureSession {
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
                Err(
                    MediaError::BackendUnavailable("wgc worker exited during startup".to_owned())
                        .into(),
                )
            }
        }
    }
}

#[cfg(target_os = "windows")]
fn ensure_wgc_supported() -> Result<(), EmumbleError> {
    let supported = GraphicsCaptureSession::IsSupported().map_err(|err| {
        MediaError::BackendUnavailable(format!("WGC IsSupported query failed: {err}"))
    })?;
    if !supported {
        return Err(MediaError::BackendUnavailable(
            "Windows Graphics Capture is not supported on this host".to_owned(),
        )
        .into());
    }
    Ok(())
}
