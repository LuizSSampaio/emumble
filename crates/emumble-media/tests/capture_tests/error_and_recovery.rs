//! Tests for terminal capture errors and Wayland portal non-recovery behavior.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emumble_core::error::EmumbleError;
use emumble_media::hal::{ActiveCaptureSession, CaptureSessionEvent, ScreenCaptureHal};
use emumble_media::{
    CapturedVideoFrame, LiveScreenCapture, ScreenCaptureBackendKind, ScreenCaptureConfig,
    ScreenCaptureProvider, ThumbnailPreview,
};
use tokio::sync::mpsc;

struct TestSession {
    source_id: String,
    _frame_tx: Option<mpsc::Sender<CapturedVideoFrame>>,
}

impl ActiveCaptureSession for TestSession {
    fn source_id(&self) -> &str {
        &self.source_id
    }
}

struct ControlledHal {
    backend: ScreenCaptureBackendKind,
    starts: AtomicUsize,
    hold_frames: bool,
    event_tx: Mutex<Option<mpsc::Sender<CaptureSessionEvent>>>,
}

impl ControlledHal {
    fn new(backend: ScreenCaptureBackendKind, hold_frames: bool) -> Self {
        Self {
            backend,
            starts: AtomicUsize::new(0),
            hold_frames,
            event_tx: Mutex::new(None),
        }
    }

    fn send_event(&self, event: CaptureSessionEvent) {
        self.event_tx
            .lock()
            .expect("event tx lock")
            .as_ref()
            .expect("capture session started")
            .try_send(event)
            .expect("event queued");
    }
}

impl ScreenCaptureHal for ControlledHal {
    fn backend_kind(&self) -> ScreenCaptureBackendKind {
        self.backend
    }

    fn enumerate_sources(&self) -> Result<Vec<emumble_media::CaptureSourceInfo>, EmumbleError> {
        Ok(Vec::new())
    }

    fn grab_thumbnail(&self, _source_id: &str) -> Result<Option<ThumbnailPreview>, EmumbleError> {
        Ok(None)
    }

    fn start_session(
        &self,
        config: &ScreenCaptureConfig,
        frame_tx: mpsc::Sender<CapturedVideoFrame>,
        event_tx: mpsc::Sender<CaptureSessionEvent>,
    ) -> Result<Box<dyn ActiveCaptureSession>, EmumbleError> {
        self.starts.fetch_add(1, Ordering::AcqRel);
        *self.event_tx.lock().expect("event tx lock") = Some(event_tx);
        Ok(Box::new(TestSession {
            source_id: config.source_id.clone(),
            _frame_tx: self.hold_frames.then_some(frame_tx),
        }))
    }
}

fn wait_until(timeout: Duration, mut cond: impl FnMut() -> bool) {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if cond() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("condition not met within {timeout:?}");
}

#[test]
fn capture_error_event_stops_the_session_without_retrying() {
    let hal = Arc::new(ControlledHal::new(
        ScreenCaptureBackendKind::X11MitShm,
        true,
    ));
    let capture = LiveScreenCapture::new(Arc::clone(&hal) as _);
    capture.start_capture("test-screen").expect("start capture");
    assert!(capture.is_capturing());

    hal.send_event(CaptureSessionEvent::Error {
        reason: "backend exploded".to_owned(),
    });
    wait_until(Duration::from_secs(2), || !capture.is_capturing());
    assert_eq!(hal.starts.load(Ordering::Acquire), 1);
    assert_eq!(
        capture.status().last_error.as_deref(),
        Some("backend exploded")
    );
}

#[test]
fn wayland_capture_channel_close_does_not_reopen_the_portal_prompt() {
    let hal = Arc::new(ControlledHal::new(
        ScreenCaptureBackendKind::WaylandPortalPipeWire,
        false,
    ));
    let capture = LiveScreenCapture::new(Arc::clone(&hal) as _);
    capture
        .start_capture("wayland-portal")
        .expect("start capture");
    wait_until(Duration::from_secs(2), || !capture.is_capturing());
    assert_eq!(
        hal.starts.load(Ordering::Acquire),
        1,
        "Wayland portal capture must not auto-resume and re-prompt"
    );
    assert!(
        capture
            .status()
            .last_error
            .as_deref()
            .is_some_and(|err| err.contains("wayland portal capture ended"))
    );
}
