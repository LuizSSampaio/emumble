//! Internal coordinator state, generation guards, and session teardown helpers.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use emumble_core::error::EmumbleError;
use emumble_core::events::UiWaker;
use tokio::sync::broadcast;
use tokio::task::JoinHandle;

use super::{
    VdoCoordinatorEvent, VdoInboundAudioSink, VdoInboundVideoSink, VdoKeyframeRequestSink,
};
use crate::protocol::sanitize::PasswordMode;
use crate::signaling::SignalingClient;
use crate::traits::{
    VdoError, VdoRoomId, VdoSignalingConfig, VdoSignalingState, VdoStreamInfo, VdoStreamState,
    WebRtcMetrics,
};
use crate::webrtc::config::WebRtcPeerConfig;
use crate::webrtc::{PublisherSession, ViewerSession};

pub(crate) struct CoordinatorState {
    pub signaling_state: VdoSignalingState,
    pub signaling: Option<SignalingClient>,
    pub config: Option<VdoSignalingConfig>,
    pub peer_cfg: Option<WebRtcPeerConfig>,
    pub room_id: Option<VdoRoomId>,
    pub room_password_mode: PasswordMode,
    pub next_stream_gen: u64,
    pub publishers: HashMap<String, Arc<PublisherSession>>,
    pub subscribers: HashMap<String, Arc<ViewerSession>>,
    pub hashed_to_raw_pub: HashMap<String, String>,
    pub hashed_to_raw_sub: HashMap<String, String>,
    pub pending_retry_subs: HashSet<String>,
    pub stream_infos: HashMap<String, VdoStreamInfo>,
    pub latest_metrics: HashMap<String, WebRtcMetrics>,
}

impl Default for CoordinatorState {
    fn default() -> Self {
        Self {
            signaling_state: VdoSignalingState::Disconnected,
            signaling: None,
            config: None,
            peer_cfg: None,
            room_id: None,
            room_password_mode: PasswordMode::Default,
            next_stream_gen: 1,
            publishers: HashMap::new(),
            subscribers: HashMap::new(),
            hashed_to_raw_pub: HashMap::new(),
            hashed_to_raw_sub: HashMap::new(),
            pending_retry_subs: HashSet::new(),
            stream_infos: HashMap::new(),
            latest_metrics: HashMap::new(),
        }
    }
}

pub(crate) struct CoordinatorInner {
    pub session_gen: AtomicU64,
    pub state: Mutex<CoordinatorState>,
    pub keyframe_sink: Arc<Mutex<Option<Arc<dyn VdoKeyframeRequestSink>>>>,
    pub video_sink: Arc<Mutex<Option<Arc<dyn VdoInboundVideoSink>>>>,
    pub audio_sink: Arc<Mutex<Option<Arc<dyn VdoInboundAudioSink>>>>,
    pub events_tx: broadcast::Sender<VdoCoordinatorEvent>,
    pub waker: Arc<dyn UiWaker>,
    pub signal_task: Mutex<Option<JoinHandle<()>>>,
    pub turn_discovery_enabled: bool,
}

impl CoordinatorInner {
    pub fn emit(&self, event: VdoCoordinatorEvent) {
        let _ = self.events_tx.send(event);
        self.waker.wake();
    }

    pub fn next_generation(&self, guard: &mut CoordinatorState) -> u64 {
        let g = guard.next_stream_gen;
        guard.next_stream_gen = guard.next_stream_gen.saturating_add(1);
        g
    }

    pub fn is_pub_current(&self, stream_id: &str, generation: u64) -> bool {
        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .publishers
            .get(stream_id)
            .is_some_and(|p| p.generation == generation)
    }

    pub fn is_sub_current(&self, stream_id: &str, generation: u64) -> bool {
        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .subscribers
            .get(stream_id)
            .is_some_and(|s| s.generation == generation)
    }
}

pub(crate) async fn stop_publish_inner(
    inner: &Arc<CoordinatorInner>,
    stream_id: &str,
) -> Result<(), EmumbleError> {
    let (session, signaling, updated) = {
        let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let session = guard.publishers.remove(stream_id);
        if let Some(ref s) = session {
            guard.hashed_to_raw_pub.remove(&s.hashed_stream_id);
        }
        guard.latest_metrics.remove(stream_id);
        let updated = guard.stream_infos.get_mut(stream_id).map(|info| {
            info.state = VdoStreamState::Stopped;
            info.clone()
        });
        (session, guard.signaling.clone(), updated)
    };
    let Some(session) = session else {
        return Err(VdoError::StreamNotFound(stream_id.to_owned()).into());
    };
    if let Some(sig) = signaling {
        sig.stop_seed(&session.hashed_stream_id);
    }
    session.close_all().await;
    if let Some(info) = updated {
        inner.emit(VdoCoordinatorEvent::StreamUpdated(info));
    }
    inner.emit(VdoCoordinatorEvent::PeerClosed {
        stream_id: stream_id.to_owned(),
        reason: "publish stopped".to_owned(),
    });
    Ok(())
}

pub(crate) async fn unsubscribe_inner(
    inner: &Arc<CoordinatorInner>,
    stream_id: &str,
) -> Result<(), EmumbleError> {
    unsubscribe_with_reason(inner, stream_id, "unsubscribed".to_owned()).await
}

pub(crate) async fn unsubscribe_with_reason(
    inner: &Arc<CoordinatorInner>,
    stream_id: &str,
    reason: String,
) -> Result<(), EmumbleError> {
    let (session, signaling, updated) = {
        let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let session = guard.subscribers.remove(stream_id);
        if let Some(ref s) = session {
            guard.hashed_to_raw_sub.remove(&s.hashed_stream_id);
        }
        guard.latest_metrics.remove(stream_id);
        let updated = guard.stream_infos.get_mut(stream_id).map(|info| {
            info.state = VdoStreamState::Stopped;
            info.clone()
        });
        (session, guard.signaling.clone(), updated)
    };
    let Some(session) = session else {
        return Err(VdoError::StreamNotFound(stream_id.to_owned()).into());
    };
    if let Some(sig) = signaling {
        sig.stop_play(&session.hashed_stream_id);
    }
    session.close().await;
    if let Some(info) = updated {
        inner.emit(VdoCoordinatorEvent::StreamUpdated(info));
    }
    inner.emit(VdoCoordinatorEvent::PeerClosed {
        stream_id: stream_id.to_owned(),
        reason,
    });
    Ok(())
}

pub(crate) async fn teardown_all(inner: &Arc<CoordinatorInner>) {
    inner.session_gen.fetch_add(1, Ordering::AcqRel);
    let (pubs, subs, signaling, task) = {
        let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.signaling_state = VdoSignalingState::Disconnecting;
        guard.room_id = None;
        guard.hashed_to_raw_pub.clear();
        guard.hashed_to_raw_sub.clear();
        guard.pending_retry_subs.clear();
        guard.latest_metrics.clear();
        for info in guard.stream_infos.values_mut() {
            info.state = VdoStreamState::Stopped;
        }
        let pubs: Vec<Arc<PublisherSession>> = guard.publishers.drain().map(|(_, s)| s).collect();
        let subs: Vec<Arc<ViewerSession>> = guard.subscribers.drain().map(|(_, s)| s).collect();
        let sig = guard.signaling.take();
        let task = inner
            .signal_task
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        (pubs, subs, sig, task)
    };
    inner.emit(VdoCoordinatorEvent::SignalingStateChanged(
        VdoSignalingState::Disconnecting,
    ));
    for p in pubs {
        p.close_all().await;
    }
    for s in subs {
        s.close().await;
    }
    if let Some(sig) = signaling {
        sig.disconnect().await;
    }
    if let Some(handle) = task {
        handle.abort();
    }
    inner
        .state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .signaling_state = VdoSignalingState::Disconnected;
    inner.emit(VdoCoordinatorEvent::SignalingStateChanged(
        VdoSignalingState::Disconnected,
    ));
}
