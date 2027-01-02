//! Multi-peer WebRTC publisher session managing per-viewer peer connections.

mod media;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use rtc::peer_connection::sdp::RTCSessionDescription;

use super::config::WebRtcPeerConfig;
use super::publisher_peer::PublisherPeer;
use crate::live::VdoKeyframeRequestSink;
use crate::protocol::sanitize::PasswordMode;
use crate::signaling::SignalingClient;
use crate::traits::{VdoError, VdoVideoCodec, WebRtcMetrics};

/// Callback invoked when publisher peer telemetry updates.
pub type PublisherMetricsCb = Arc<dyn Fn(&str, WebRtcMetrics, String) + Send + Sync>;
/// Callback invoked when a publisher peer closes (`stream_id`, `peer_uuid`, `reason`).
pub type PublisherPeerClosedCb = Arc<dyn Fn(&str, &str, String) + Send + Sync>;

/// Callbacks from a [`PublisherSession`] peer back into
/// [`LiveVdoCoordinator`](crate::LiveVdoCoordinator).
pub struct PublisherObserver {
    pub on_metrics: PublisherMetricsCb,
    pub on_peer_closed: PublisherPeerClosedCb,
    pub keyframe_sink: Arc<Mutex<Option<Arc<dyn VdoKeyframeRequestSink>>>>,
}

/// Active WebRTC publisher session fanning out media to all connected viewer peers.
pub struct PublisherSession {
    pub raw_stream_id: String,
    pub hashed_stream_id: String,
    pub video_codec: VdoVideoCodec,
    pub has_audio: bool,
    pub password_mode: PasswordMode,
    pub generation: u64,
    peer_cfg: WebRtcPeerConfig,
    pub(super) signaling: SignalingClient,
    observer: Arc<PublisherObserver>,
    pub(super) peers: Mutex<HashMap<String, Arc<PublisherPeer>>>,
    pub(super) prev_pts_us: Mutex<Option<u64>>,
    pub(super) closed: AtomicBool,
}

/// Configuration for constructing a [`PublisherSession`].
pub struct PublisherSessionArgs {
    pub raw_stream_id: String,
    pub hashed_stream_id: String,
    pub video_codec: VdoVideoCodec,
    pub has_audio: bool,
    pub password_mode: PasswordMode,
    pub generation: u64,
    pub peer_cfg: WebRtcPeerConfig,
    pub signaling: SignalingClient,
    pub observer: Arc<PublisherObserver>,
}

impl PublisherSession {
    pub fn new(args: PublisherSessionArgs) -> Self {
        Self {
            raw_stream_id: args.raw_stream_id,
            hashed_stream_id: args.hashed_stream_id,
            video_codec: args.video_codec,
            has_audio: args.has_audio,
            password_mode: args.password_mode,
            generation: args.generation,
            peer_cfg: args.peer_cfg,
            signaling: args.signaling,
            observer: args.observer,
            peers: Mutex::new(HashMap::new()),
            prev_pts_us: Mutex::new(None),
            closed: AtomicBool::new(false),
        }
    }

    /// Creates and negotiates a dedicated `PeerConnection` + `TrackLocalStaticSample`s for `peer_uuid`.
    pub async fn add_viewer(&self, peer_uuid: String) -> Result<(), VdoError> {
        if self.closed.load(Ordering::Acquire) {
            return Ok(());
        }
        let old = self
            .peers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&peer_uuid);
        if let Some(prev) = old {
            prev.close().await;
        }

        let peer = PublisherPeer::prepare(super::publisher_peer::PublisherPeerArgs {
            peer_uuid: peer_uuid.clone(),
            raw_stream_id: self.raw_stream_id.clone(),
            hashed_stream_id: self.hashed_stream_id.clone(),
            video_codec: self.video_codec,
            has_audio: self.has_audio,
            password_mode: self.password_mode.clone(),
            peer_cfg: &self.peer_cfg,
            signaling: self.signaling.clone(),
            observer: Arc::clone(&self.observer),
        })
        .await?;

        let (rejected_closed, displaced) = {
            let mut guard = self.peers.lock().unwrap_or_else(|e| e.into_inner());
            if self.closed.load(Ordering::Acquire) {
                (true, None)
            } else {
                (false, guard.insert(peer_uuid.clone(), Arc::clone(&peer)))
            }
        };
        if let Some(prev) = displaced {
            prev.close().await;
        }
        if rejected_closed {
            peer.close().await;
            return Ok(());
        }
        self.signaling.track_peer(peer_uuid.clone());
        if self.closed.load(Ordering::Acquire) {
            let removed = {
                let mut guard = self.peers.lock().unwrap_or_else(|e| e.into_inner());
                let is_same = guard.get(&peer_uuid).is_some_and(|p| Arc::ptr_eq(p, &peer));
                if is_same {
                    guard.remove(&peer_uuid)
                } else {
                    None
                }
            };
            self.signaling.untrack_peer(&peer_uuid);
            if let Some(p) = removed {
                p.close().await;
            }
            return Ok(());
        }
        if let Err(err) = peer.send_offer().await {
            let removed = {
                let mut guard = self.peers.lock().unwrap_or_else(|e| e.into_inner());
                let is_same = guard.get(&peer_uuid).is_some_and(|p| Arc::ptr_eq(p, &peer));
                if is_same {
                    guard.remove(&peer_uuid)
                } else {
                    None
                }
            };
            if let Some(p) = removed {
                self.signaling.untrack_peer(&peer_uuid);
                p.close().await;
            }
            return Err(err);
        }
        Ok(())
    }

    pub async fn apply_answer(
        &self,
        peer_uuid: &str,
        sdp: RTCSessionDescription,
        incoming_session: Option<&str>,
    ) -> Result<bool, VdoError> {
        let peer = self
            .peers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(peer_uuid)
            .cloned();
        if let Some(peer) = peer {
            peer.apply_answer(sdp, incoming_session).await
        } else {
            Ok(false)
        }
    }
}
