//! Live screen/window capture engine with pacing, bounded fanout, and pixel conversion.

pub mod convert;
mod worker;

use std::sync::{Arc, Mutex};
use std::time::Instant;

use emumble_core::error::EmumbleError;
use emumble_core::lock_unpoisoned;
use tokio::sync::mpsc;
use tracing::{debug, warn};

use self::worker::{CapturePacer, WorkerStartArgs, spawn_capture_worker};
use crate::hal::{CaptureSessionEvent, ScreenCaptureHal};
use crate::platform::ScreenCaptureBackendKind;
use crate::platform::session::TokioWorkerThread;
use crate::traits::{
    CaptureSource, CapturedVideoFrame, MediaError, ScreenCaptureConfig, ScreenCaptureProvider,
    ThumbnailPreview, VideoFrameSink, validate_non_empty_id,
};

pub use self::convert::frame_to_preview_decoded;

/// Bounded per-subscriber frame queue capacity (prevents slow consumers from OOMing).
pub const FRAME_CHANNEL_CAPACITY: usize = 8;

const HAL_FRAME_CAPACITY: usize = 16;
const EVENT_CHANNEL_CAPACITY: usize = 32;

/// Observable status snapshot for [`LiveScreenCapture`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CaptureEngineStatus {
    pub capturing: bool,
    pub source_id: Option<String>,
    pub dimensions: Option<(u32, u32)>,
    pub restore_token: Option<String>,
    pub published_frames: u64,
    pub repaced_frames: u64,
    pub dropped_frames: u64,
    pub access_lost_count: u64,
    pub recovering: bool,
    pub last_error: Option<String>,
}

struct CaptureShared {
    status: Mutex<CaptureEngineStatus>,
    sink: Mutex<Option<Arc<dyn VideoFrameSink>>>,
    frame_subs: Mutex<Vec<mpsc::Sender<CapturedVideoFrame>>>,
    event_subs: Mutex<Vec<mpsc::Sender<CaptureSessionEvent>>>,
    latest_frame: Mutex<Option<CapturedVideoFrame>>,
}

impl CaptureShared {
    fn new() -> Self {
        Self {
            status: Mutex::new(CaptureEngineStatus::default()),
            sink: Mutex::new(None),
            frame_subs: Mutex::new(Vec::new()),
            event_subs: Mutex::new(Vec::new()),
            latest_frame: Mutex::new(None),
        }
    }

    fn handle_event(
        &self,
        pacer: &mut CapturePacer,
        event: &CaptureSessionEvent,
        last_publish: &mut Instant,
    ) -> bool {
        match event {
            CaptureSessionEvent::Resized { width, height } => {
                lock_unpoisoned(&self.status).dimensions = Some((*width, *height));
                false
            }
            CaptureSessionEvent::RestoreTokenUpdated { token } => {
                lock_unpoisoned(&self.status).restore_token = Some(token.clone());
                false
            }
            CaptureSessionEvent::AccessLost { reason } => {
                debug!(reason = %reason, "screen capture access lost; re-pacing during recovery");
                {
                    let mut st = lock_unpoisoned(&self.status);
                    st.recovering = true;
                    st.access_lost_count = st.access_lost_count.saturating_add(1);
                    st.last_error = Some(reason.clone());
                }
                if let Some(repaced) = pacer.repace_last_frame() {
                    self.publish_frame(pacer, repaced);
                    *last_publish = Instant::now();
                }
                false
            }
            CaptureSessionEvent::Closed { reason } => {
                debug!(reason = %reason, "screen capture session closed");
                let mut st = lock_unpoisoned(&self.status);
                st.capturing = false;
                st.recovering = false;
                true
            }
            CaptureSessionEvent::Error { reason } => {
                warn!(reason = %reason, "screen capture session error");
                self.set_error(reason);
                true
            }
        }
    }

    fn publish_frame(&self, pacer: &CapturePacer, frame: CapturedVideoFrame) {
        *lock_unpoisoned(&self.latest_frame) = Some(frame.clone());
        {
            let mut st = lock_unpoisoned(&self.status);
            st.dimensions = Some((frame.meta.width, frame.meta.height));
            st.published_frames = pacer.published_frames();
            st.repaced_frames = pacer.repaced_frames();
        }
        if let Some(sink) = lock_unpoisoned(&self.sink).clone() {
            sink.on_frame(frame.clone());
        }
        let mut dropped = 0u64;
        lock_unpoisoned(&self.frame_subs).retain(|tx| match tx.try_send(frame.clone()) {
            Ok(()) => true,
            Err(mpsc::error::TrySendError::Full(_)) => {
                dropped += 1;
                true
            }
            Err(mpsc::error::TrySendError::Closed(_)) => false,
        });
        if dropped > 0 {
            let mut st = lock_unpoisoned(&self.status);
            st.dropped_frames = st.dropped_frames.saturating_add(dropped);
        }
    }

    fn broadcast_event(&self, event: CaptureSessionEvent) {
        lock_unpoisoned(&self.event_subs).retain(|tx| {
            !matches!(
                tx.try_send(event.clone()),
                Err(mpsc::error::TrySendError::Closed(_))
            )
        });
    }

    fn set_error(&self, err: impl Into<String>) {
        lock_unpoisoned(&self.status).last_error = Some(err.into());
    }
}

/// Live screen/window capture coordinator backed by a [`ScreenCaptureHal`].
pub struct LiveScreenCapture {
    hal: Arc<dyn ScreenCaptureHal>,
    shared: Arc<CaptureShared>,
    lifecycle: Mutex<()>,
    worker: Mutex<Option<TokioWorkerThread>>,
}

impl std::fmt::Debug for LiveScreenCapture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LiveScreenCapture")
            .field("backend", &self.hal.backend_kind())
            .field("status", &self.status())
            .finish()
    }
}

impl LiveScreenCapture {
    /// Creates a new lazy capture coordinator around `hal`.
    pub fn new(hal: Arc<dyn ScreenCaptureHal>) -> Self {
        Self {
            hal,
            shared: Arc::new(CaptureShared::new()),
            lifecycle: Mutex::new(()),
            worker: Mutex::new(None),
        }
    }

    /// Returns the underlying screen capture HAL.
    pub fn hal(&self) -> &Arc<dyn ScreenCaptureHal> {
        &self.hal
    }

    /// Returns the active screen capture backend technology.
    pub fn backend_kind(&self) -> ScreenCaptureBackendKind {
        self.hal.backend_kind()
    }

    /// Returns `true` when the active capture backend provides a native OS display selector.
    pub fn has_native_display_selector(&self) -> bool {
        self.hal.backend_kind().has_native_display_selector()
    }

    /// Returns a snapshot of current capture engine status and frame counters.
    pub fn status(&self) -> CaptureEngineStatus {
        lock_unpoisoned(&self.shared.status).clone()
    }

    /// Returns `true` if a capture session is currently active.
    pub fn is_capturing(&self) -> bool {
        lock_unpoisoned(&self.shared.status).capturing
    }

    /// Returns the most recently published captured frame, if any.
    pub fn latest_frame(&self) -> Option<CapturedVideoFrame> {
        lock_unpoisoned(&self.shared.latest_frame).clone()
    }

    /// Sets or clears the synchronous frame sink receiving every paced frame.
    pub fn set_frame_sink(&self, sink: Option<Arc<dyn VideoFrameSink>>) {
        *lock_unpoisoned(&self.shared.sink) = sink;
    }

    /// Grabs a single thumbnail preview for `source_id` via the HAL.
    pub fn grab_thumbnail(
        &self,
        source_id: &str,
    ) -> Result<Option<ThumbnailPreview>, EmumbleError> {
        validate_non_empty_id("source_id", source_id)?;
        self.hal.grab_thumbnail(source_id)
    }

    /// Subscribes to a bounded stream of paced captured video frames.
    pub fn subscribe_frames(&self) -> Option<mpsc::Receiver<CapturedVideoFrame>> {
        let (tx, rx) = mpsc::channel(FRAME_CHANNEL_CAPACITY);
        lock_unpoisoned(&self.shared.frame_subs).push(tx);
        Some(rx)
    }

    /// Subscribes to asynchronous capture session lifecycle events.
    pub fn subscribe_events(&self) -> mpsc::Receiver<CaptureSessionEvent> {
        let (tx, rx) = mpsc::channel(EVENT_CHANNEL_CAPACITY);
        lock_unpoisoned(&self.shared.event_subs).push(tx);
        rx
    }

    /// Starts capturing frames using a full [`ScreenCaptureConfig`].
    pub fn start_capture_with_config(
        &self,
        config: ScreenCaptureConfig,
    ) -> Result<(), EmumbleError> {
        let mut config = config;
        if config.persist_token.is_none() {
            config.persist_token = lock_unpoisoned(&self.shared.status).restore_token.clone();
        }
        config.validate()?;
        let _lifecycle = lock_unpoisoned(&self.lifecycle);
        self.stop_capture_locked();

        let pacer = CapturePacer::new(config.target_fps)?;
        let (frame_tx, frame_rx) = mpsc::channel(HAL_FRAME_CAPACITY);
        let (event_tx, event_rx) = mpsc::channel(EVENT_CHANNEL_CAPACITY);
        let session = self.hal.start_session(&config, frame_tx, event_tx)?;
        let restore_token = session
            .restore_token()
            .or_else(|| config.persist_token.clone());

        {
            let mut st = lock_unpoisoned(&self.shared.status);
            st.capturing = true;
            st.source_id = Some(config.source_id.clone());
            st.dimensions = None;
            st.restore_token = restore_token;
            st.recovering = false;
            st.last_error = None;
        }
        *lock_unpoisoned(&self.shared.latest_frame) = None;

        let worker = spawn_capture_worker(WorkerStartArgs {
            hal: Arc::clone(&self.hal),
            config,
            session,
            frame_rx,
            event_rx,
            pacer,
            shared: Arc::clone(&self.shared),
        })
        .map_err(|err| {
            MediaError::BackendUnavailable(format!("capture worker spawn failed: {err}"))
        })?;

        *lock_unpoisoned(&self.worker) = Some(worker);
        Ok(())
    }

    fn stop_capture_locked(&self) {
        if let Some(mut worker) = lock_unpoisoned(&self.worker).take() {
            worker.stop_and_join();
        }
        let mut st = lock_unpoisoned(&self.shared.status);
        st.capturing = false;
        st.recovering = false;
    }
}

impl ScreenCaptureProvider for LiveScreenCapture {
    fn list_sources(&self) -> Result<Vec<CaptureSource>, EmumbleError> {
        self.hal.enumerate_sources()
    }

    fn start_capture(&self, source_id: &str) -> Result<(), EmumbleError> {
        validate_non_empty_id("source_id", source_id)?;
        self.start_capture_with_config(ScreenCaptureConfig::new(source_id))
    }

    fn stop_capture(&self) -> Result<(), EmumbleError> {
        let _lifecycle = lock_unpoisoned(&self.lifecycle);
        self.stop_capture_locked();
        Ok(())
    }
}

impl Drop for LiveScreenCapture {
    fn drop(&mut self) {
        let _ = self.stop_capture();
    }
}

/// Re-exports the `pacer` module path for direct consumer and integration-test access.
pub mod pacer {
    pub use super::worker::CapturePacer;
}
