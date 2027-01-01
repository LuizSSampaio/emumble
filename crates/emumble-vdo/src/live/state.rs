//! Internal coordinator state, per-session entries, and generation guards.

mod teardown;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use emumble_core::events::UiWaker;
use tokio::sync::broadcast;
use tokio::task::JoinHandle;

use super::{
    VdoCoordinatorEvent, VdoInboundAudioSink, VdoInboundVideoSink, VdoKeyframeRequestSink,
};
use crate::protocol::sanitize::PasswordMode;
use crate::signaling::SignalingClient;
use crate::traits::{
    VdoRoomId, VdoSignalingConfig, VdoSignalingState, VdoStreamInfo, WebRtcMetrics,
};
use crate::webrtc::config::WebRtcPeerConfig;
use crate::webrtc::{PublisherSession, ViewerSession};

pub(crate) use self::teardown::{
    stop_publish_if_gen, stop_publish_inner, teardown_all, unsubscribe_inner,
    unsubscribe_with_reason_if_gen,
};

pub(crate) struct PubEntry {
    pub session: Arc<PublisherSession>,
    pub signaling: SignalingClient,
    pub signal_task: Option<JoinHandle<()>>,
    pub signaling_state: VdoSignalingState,
}

pub(crate) struct SubEntry {
    pub session: Arc<ViewerSession>,
    pub signaling: SignalingClient,
    pub signal_task: Option<JoinHandle<()>>,
    pub signaling_state: VdoSignalingState,
}

pub(crate) struct CoordinatorState {
    pub signaling_state: VdoSignalingState,
    pub room_signaling_state: VdoSignalingState,
    pub tearing_down: bool,
    pub signaling: Option<SignalingClient>,
    pub config: Option<VdoSignalingConfig>,
    pub peer_cfg: Option<WebRtcPeerConfig>,
    pub peer_cfg_cache: Option<(VdoSignalingConfig, WebRtcPeerConfig, Instant)>,
    pub room_id: Option<VdoRoomId>,
    pub room_password_mode: PasswordMode,
    pub next_stream_gen: u64,
    pub pending_pub_gens: HashMap<String, u64>,
    pub pending_sub_gens: HashMap<String, u64>,
    pub publishers: HashMap<String, PubEntry>,
    pub subscribers: HashMap<String, SubEntry>,
    pub hashed_to_raw_pub: HashMap<String, String>,
    pub hashed_to_raw_sub: HashMap<String, String>,
    pub pending_retry_subs: HashSet<String>,
    pub pub_stream_infos: HashMap<String, VdoStreamInfo>,
    pub sub_stream_infos: HashMap<String, VdoStreamInfo>,
    pub pub_metrics: HashMap<String, WebRtcMetrics>,
    pub sub_metrics: HashMap<String, WebRtcMetrics>,
}

impl Default for CoordinatorState {
    fn default() -> Self {
        Self {
            signaling_state: VdoSignalingState::Disconnected,
            room_signaling_state: VdoSignalingState::Disconnected,
            tearing_down: false,
            signaling: None,
            config: None,
            peer_cfg: None,
            peer_cfg_cache: None,
            room_id: None,
            room_password_mode: PasswordMode::Default,
            next_stream_gen: 1,
            pending_pub_gens: HashMap::new(),
            pending_sub_gens: HashMap::new(),
            publishers: HashMap::new(),
            subscribers: HashMap::new(),
            hashed_to_raw_pub: HashMap::new(),
            hashed_to_raw_sub: HashMap::new(),
            pending_retry_subs: HashSet::new(),
            pub_stream_infos: HashMap::new(),
            sub_stream_infos: HashMap::new(),
            pub_metrics: HashMap::new(),
            sub_metrics: HashMap::new(),
        }
    }
}

pub(crate) struct CoordinatorInner {
    pub session_gen: AtomicU64,
    pub teardown_gen: AtomicU64,
    pub state: Mutex<CoordinatorState>,
    pub peer_cfg_lock: tokio::sync::Mutex<()>,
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
            .is_some_and(|p| p.session.generation == generation)
    }

    pub fn is_sub_current(&self, stream_id: &str, generation: u64) -> bool {
        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .subscribers
            .get(stream_id)
            .is_some_and(|s| s.session.generation == generation)
    }

    pub fn recompute_signaling_state(&self) {
        let changed = {
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if guard.tearing_down {
                return;
            }
            let next = aggregate_state(&guard);
            if guard.signaling_state == next {
                None
            } else {
                guard.signaling_state = next;
                Some(next)
            }
        };
        if let Some(state) = changed {
            self.emit(VdoCoordinatorEvent::SignalingStateChanged(state));
        }
    }
}

fn state_rank(state: VdoSignalingState) -> u8 {
    match state {
        VdoSignalingState::Connected => 4,
        VdoSignalingState::Reconnecting => 3,
        VdoSignalingState::Connecting => 2,
        VdoSignalingState::Disconnecting => 1,
        VdoSignalingState::Disconnected => 0,
    }
}

pub(super) fn aggregate_state(guard: &CoordinatorState) -> VdoSignalingState {
    let mut best = guard.room_signaling_state;
    for entry in guard.publishers.values() {
        if state_rank(entry.signaling_state) > state_rank(best) {
            best = entry.signaling_state;
        }
    }
    for entry in guard.subscribers.values() {
        if state_rank(entry.signaling_state) > state_rank(best) {
            best = entry.signaling_state;
        }
    }
    best
}

pub(crate) fn remove_mapping_if_eq(map: &mut HashMap<String, String>, hashed: &str, raw: &str) {
    if map.get(hashed).is_some_and(|v| v == raw) {
        map.remove(hashed);
    }
}
