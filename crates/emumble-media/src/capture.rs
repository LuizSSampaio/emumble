//! Live screen/window capture engine with pacing, bounded fanout, and pixel conversion.

pub mod convert;
mod engine;
mod fanout;
pub mod pacer;
pub mod preview;
mod thumbnail;

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use emumble_core::error::EmumbleError;
use tokio::sync::{Notify, mpsc};

use self::engine::{ActiveWorker, WorkerStartArgs, spawn_capture_worker};
use self::fanout::CaptureShared;
use self::pacer::CapturePacer;
use crate::hal::{CaptureSessionEvent, ScreenCaptureHal};
use crate::traits::{
    CaptureSource, CapturedVideoFrame, MediaError, ScreenCaptureConfig, ScreenCaptureProvider,
    ThumbnailPreview, VideoFrameSink, validate_non_empty_id,
};

pub use fanout::{CaptureEngineStatus, FRAME_CHANNEL_CAPACITY};

const HAL_FRAME_CAPACITY: usize = 16;
const EVENT_CHANNEL_CAPACITY: usize = 32;

/// Live screen/window capture coordinator backed by a [`ScreenCaptureHal`].
pub struct LiveScreenCapture {
    hal: Arc<dyn ScreenCaptureHal>,
    shared: Arc<CaptureShared>,
    lifecycle: Mutex<()>,
    worker: Mutex<Option<ActiveWorker>>,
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
    pub fn backend_kind(&self) -> crate::platform::ScreenCaptureBackendKind {
        self.hal.backend_kind()
    }

    /// Returns `true` when the active capture backend provides a native OS display selector.
    pub fn has_native_display_selector(&self) -> bool {
        self.hal.backend_kind().has_native_display_selector()
    }

    /// Returns a snapshot of current capture engine status and frame counters.
    pub fn status(&self) -> CaptureEngineStatus {
        self.shared
            .status
            .lock()
            .expect("capture status lock")
            .clone()
    }

    /// Returns `true` if a capture session is currently active.
    pub fn is_capturing(&self) -> bool {
        self.shared
            .status
            .lock()
            .expect("capture status lock")
            .capturing
    }

    /// Returns the most recently published captured frame, if any.
    pub fn latest_frame(&self) -> Option<CapturedVideoFrame> {
        self.shared
            .latest_frame
            .lock()
            .expect("latest frame lock")
            .clone()
    }

    /// Sets or clears the synchronous frame sink receiving every paced frame.
    pub fn set_frame_sink(&self, sink: Option<Arc<dyn VideoFrameSink>>) {
        *self.shared.sink.lock().expect("capture sink lock") = sink;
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
        self.shared
            .frame_subs
            .lock()
            .expect("frame subs lock")
            .push(tx);
        Some(rx)
    }

    /// Subscribes to asynchronous capture session lifecycle events.
    pub fn subscribe_events(&self) -> mpsc::Receiver<CaptureSessionEvent> {
        let (tx, rx) = mpsc::channel(EVENT_CHANNEL_CAPACITY);
        self.shared
            .event_subs
            .lock()
            .expect("event subs lock")
            .push(tx);
        rx
    }

    /// Starts capturing frames using a full [`ScreenCaptureConfig`].
    pub fn start_capture_with_config(
        &self,
        config: ScreenCaptureConfig,
    ) -> Result<(), EmumbleError> {
        let mut config = config;
        if config.persist_token.is_none() {
            config.persist_token = self
                .shared
                .status
                .lock()
                .expect("capture status lock")
                .restore_token
                .clone();
        }
        config.validate()?;
        let _lifecycle = self.lifecycle.lock().expect("capture lifecycle lock");
        self.stop_capture_locked();

        let pacer = CapturePacer::new(config.target_fps)?;
        let (frame_tx, frame_rx) = mpsc::channel(HAL_FRAME_CAPACITY);
        let (event_tx, event_rx) = mpsc::channel(EVENT_CHANNEL_CAPACITY);
        let session = self.hal.start_session(&config, frame_tx, event_tx)?;
        let restore_token = session
            .restore_token()
            .or_else(|| config.persist_token.clone());

        {
            let mut st = self.shared.status.lock().expect("capture status lock");
            st.capturing = true;
            st.source_id = Some(config.source_id.clone());
            st.dimensions = None;
            st.restore_token = restore_token;
            st.recovering = false;
            st.last_error = None;
        }
        *self.shared.latest_frame.lock().expect("latest frame lock") = None;

        let worker = spawn_capture_worker(WorkerStartArgs {
            hal: Arc::clone(&self.hal),
            config,
            session,
            frame_rx,
            event_rx,
            pacer,
            shared: Arc::clone(&self.shared),
            stop_flag: Arc::new(AtomicBool::new(false)),
            stop_notify: Arc::new(Notify::new()),
        })
        .map_err(|err| {
            MediaError::BackendUnavailable(format!("capture worker spawn failed: {err}"))
        })?;

        *self.worker.lock().expect("capture worker lock") = Some(worker);
        Ok(())
    }

    fn stop_capture_locked(&self) {
        let worker = self.worker.lock().expect("capture worker lock").take();
        if let Some(worker) = worker {
            worker.stop();
        }
        let mut st = self.shared.status.lock().expect("capture status lock");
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
        let _lifecycle = self.lifecycle.lock().expect("capture lifecycle lock");
        self.stop_capture_locked();
        Ok(())
    }
}

impl Drop for LiveScreenCapture {
    fn drop(&mut self) {
        let _ = self.stop_capture();
    }
}
