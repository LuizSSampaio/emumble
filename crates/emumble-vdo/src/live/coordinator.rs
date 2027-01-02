//! [`LiveVdoCoordinator`] struct, media injection, and sink registration.

use std::fmt;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use emumble_core::error::EmumbleError;
use emumble_core::events::{NoopUiWaker, UiWaker};
use tokio::sync::broadcast;

use super::state::{CoordinatorInner, CoordinatorState};
use super::{
    VdoCoordinatorEvent, VdoEncodedVideoFrame, VdoInboundAudioSink, VdoInboundVideoSink,
    VdoKeyframeRequestSink,
};
use crate::webrtc::PublisherSession;

const EVENT_CHANNEL_CAPACITY: usize = 256;

/// Live [`VdoCoordinator`](crate::traits::VdoCoordinator) backed by
/// [`SignalingClient`](crate::signaling::SignalingClient) and WebRTC.
#[derive(Clone)]
pub struct LiveVdoCoordinator {
    pub(crate) inner: Arc<CoordinatorInner>,
}

impl Default for LiveVdoCoordinator {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for LiveVdoCoordinator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let st = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        f.debug_struct("LiveVdoCoordinator")
            .field("signaling_state", &st.signaling_state)
            .field("room_id", &st.room_id)
            .field("publisher_count", &st.publishers.len())
            .field("subscriber_count", &st.subscribers.len())
            .finish_non_exhaustive()
    }
}

impl LiveVdoCoordinator {
    pub fn new() -> Self {
        Self::with_waker(Arc::new(NoopUiWaker))
    }

    pub fn with_waker(waker: Arc<dyn UiWaker>) -> Self {
        Self::with_options(waker, true)
    }

    pub fn with_options(waker: Arc<dyn UiWaker>, turn_discovery_enabled: bool) -> Self {
        let (events_tx, _) = broadcast::channel(EVENT_CHANNEL_CAPACITY);
        Self {
            inner: Arc::new(CoordinatorInner {
                session_gen: AtomicU64::new(0),
                teardown_gen: AtomicU64::new(0),
                state: Mutex::new(CoordinatorState::default()),
                peer_cfg_lock: tokio::sync::Mutex::new(()),
                keyframe_sink: Arc::new(Mutex::new(None)),
                video_sink: Arc::new(Mutex::new(None)),
                audio_sink: Arc::new(Mutex::new(None)),
                events_tx,
                waker,
                signal_task: Mutex::new(None),
                turn_discovery_enabled,
            }),
        }
    }

    pub fn set_keyframe_sink(&self, sink: Option<Arc<dyn VdoKeyframeRequestSink>>) {
        *self
            .inner
            .keyframe_sink
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = sink;
    }

    pub fn set_video_sink(&self, sink: Option<Arc<dyn VdoInboundVideoSink>>) {
        *self
            .inner
            .video_sink
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = sink;
    }

    pub fn set_audio_sink(&self, sink: Option<Arc<dyn VdoInboundAudioSink>>) {
        *self
            .inner
            .audio_sink
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = sink;
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<VdoCoordinatorEvent> {
        self.inner.events_tx.subscribe()
    }

    /// Requests an immediate RTCP PLI keyframe from the remote publisher for `stream_id`.
    pub fn request_remote_keyframe(&self, stream_id: &str) {
        let sub = self
            .inner
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .subscribers
            .get(stream_id)
            .map(|entry| Arc::clone(&entry.session));
        if let Some(session) = sub {
            session.request_keyframe();
        }
    }

    pub fn push_video_frame(&self, frame: VdoEncodedVideoFrame) -> Result<(), EmumbleError> {
        let pubs: Vec<Arc<PublisherSession>> = {
            let guard = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            guard
                .publishers
                .values()
                .map(|entry| Arc::clone(&entry.session))
                .collect()
        };
        for session in pubs {
            session.push_video_frame(&frame);
        }
        Ok(())
    }

    pub fn push_opus_audio(
        &self,
        opus_packet: Bytes,
        duration: Duration,
    ) -> Result<(), EmumbleError> {
        let pubs: Vec<Arc<PublisherSession>> = {
            let guard = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
            guard
                .publishers
                .values()
                .map(|entry| Arc::clone(&entry.session))
                .collect()
        };
        for session in pubs {
            session.push_opus_audio(&opus_packet, duration);
        }
        Ok(())
    }
}
