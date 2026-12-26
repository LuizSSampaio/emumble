//! Shared capture engine state, bounded subscriber fanout, and event dispatch.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use tokio::sync::mpsc;
use tracing::{debug, warn};

use super::pacer::CapturePacer;
use crate::hal::CaptureSessionEvent;
use crate::traits::{CapturedVideoFrame, VideoFrameSink};

/// Bounded per-subscriber frame queue capacity (prevents slow consumers from OOMing).
pub const FRAME_CHANNEL_CAPACITY: usize = 8;

/// Observable status snapshot for [`super::LiveScreenCapture`].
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

pub(super) struct CaptureShared {
    pub(super) status: Mutex<CaptureEngineStatus>,
    pub(super) sink: Mutex<Option<Arc<dyn VideoFrameSink>>>,
    pub(super) frame_subs: Mutex<Vec<mpsc::Sender<CapturedVideoFrame>>>,
    pub(super) event_subs: Mutex<Vec<mpsc::Sender<CaptureSessionEvent>>>,
    pub(super) latest_frame: Mutex<Option<CapturedVideoFrame>>,
}

impl CaptureShared {
    pub(super) fn new() -> Self {
        Self {
            status: Mutex::new(CaptureEngineStatus::default()),
            sink: Mutex::new(None),
            frame_subs: Mutex::new(Vec::new()),
            event_subs: Mutex::new(Vec::new()),
            latest_frame: Mutex::new(None),
        }
    }
}

pub(super) fn handle_event(
    shared: &CaptureShared,
    pacer: &mut CapturePacer,
    event: &CaptureSessionEvent,
    last_publish: &mut Instant,
) -> bool {
    match event {
        CaptureSessionEvent::Resized { width, height } => {
            shared
                .status
                .lock()
                .expect("capture status lock")
                .dimensions = Some((*width, *height));
            false
        }
        CaptureSessionEvent::RestoreTokenUpdated { token } => {
            shared
                .status
                .lock()
                .expect("capture status lock")
                .restore_token = Some(token.clone());
            false
        }
        CaptureSessionEvent::AccessLost { reason } => {
            debug!(reason = %reason, "screen capture access lost; re-pacing during recovery");
            {
                let mut st = shared.status.lock().expect("capture status lock");
                st.recovering = true;
                st.access_lost_count = st.access_lost_count.saturating_add(1);
                st.last_error = Some(reason.clone());
            }
            if let Some(repaced) = pacer.repace_last_frame() {
                publish_frame(shared, pacer, repaced);
                *last_publish = Instant::now();
            }
            false
        }
        CaptureSessionEvent::Closed { reason } => {
            debug!(reason = %reason, "screen capture session closed");
            let mut st = shared.status.lock().expect("capture status lock");
            st.capturing = false;
            st.recovering = false;
            true
        }
        CaptureSessionEvent::Error { reason } => {
            warn!(reason = %reason, "screen capture session error");
            set_error(shared, reason);
            false
        }
    }
}

pub(super) fn publish_frame(
    shared: &CaptureShared,
    pacer: &CapturePacer,
    frame: CapturedVideoFrame,
) {
    *shared.latest_frame.lock().expect("latest frame lock") = Some(frame.clone());
    {
        let mut st = shared.status.lock().expect("capture status lock");
        st.dimensions = Some((frame.meta.width, frame.meta.height));
        st.published_frames = pacer.published_frames();
        st.repaced_frames = pacer.repaced_frames();
    }
    if let Some(sink) = shared.sink.lock().expect("capture sink lock").clone() {
        sink.on_frame(frame.clone());
    }
    let mut dropped = 0u64;
    shared
        .frame_subs
        .lock()
        .expect("frame subs lock")
        .retain(|tx| match tx.try_send(frame.clone()) {
            Ok(()) => true,
            Err(mpsc::error::TrySendError::Full(_)) => {
                dropped += 1;
                true
            }
            Err(mpsc::error::TrySendError::Closed(_)) => false,
        });
    if dropped > 0 {
        let mut st = shared.status.lock().expect("capture status lock");
        st.dropped_frames = st.dropped_frames.saturating_add(dropped);
    }
}

pub(super) fn broadcast_event(shared: &CaptureShared, event: CaptureSessionEvent) {
    shared
        .event_subs
        .lock()
        .expect("event subs lock")
        .retain(|tx| {
            !matches!(
                tx.try_send(event.clone()),
                Err(mpsc::error::TrySendError::Closed(_))
            )
        });
}

pub(super) fn set_error(shared: &CaptureShared, err: impl Into<String>) {
    shared
        .status
        .lock()
        .expect("capture status lock")
        .last_error = Some(err.into());
}
