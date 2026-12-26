//! Multi-peer WebRTC publisher session managing per-viewer peer connections.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use rtc::peer_connection::sdp::RTCSessionDescription;
use rtc::peer_connection::transport::RTCIceCandidateInit;

use super::config::WebRtcPeerConfig;
use super::publisher_peer::PublisherPeer;
use crate::live::{VdoEncodedVideoFrame, VdoKeyframeRequestSink};
use crate::protocol::sanitize::PasswordMode;
use crate::protocol::wire::{OutboundSignalMessage, PeerRoute};
use crate::signaling::SignalingClient;
use crate::traits::{VdoError, VdoVideoCodec, WebRtcMetrics};

/// Callback invoked when publisher peer telemetry updates.
pub type PublisherMetricsCb = Arc<dyn Fn(&str, WebRtcMetrics, String) + Send + Sync>;
/// Callback invoked when a publisher peer closes (`stream_id`, `peer_uuid`, `reason`).
pub type PublisherPeerClosedCb = Arc<dyn Fn(&str, &str, String) + Send + Sync>;

/// Callbacks from a [`PublisherSession`] peer back into [`LiveVdoCoordinator`].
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
    signaling: SignalingClient,
    observer: Arc<PublisherObserver>,
    peers: Mutex<HashMap<String, Arc<PublisherPeer>>>,
    prev_pts_us: Mutex<Option<u64>>,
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
        }
    }

    /// Creates and negotiates a dedicated `PeerConnection` + `TrackLocalStaticSample`s for `peer_uuid`.
    pub async fn add_viewer(&self, peer_uuid: String) -> Result<(), VdoError> {
        let old = self
            .peers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&peer_uuid);
        if let Some(prev) = old {
            prev.close().await;
        }

        let peer = PublisherPeer::start(super::publisher_peer::PublisherPeerArgs {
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

        self.signaling.track_peer(peer_uuid.clone());
        self.peers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(peer_uuid, peer);
        Ok(())
    }

    pub async fn apply_answer(
        &self,
        peer_uuid: &str,
        sdp: RTCSessionDescription,
    ) -> Result<(), VdoError> {
        let peer = self
            .peers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(peer_uuid)
            .cloned();
        if let Some(peer) = peer {
            peer.apply_answer(sdp).await?;
        }
        Ok(())
    }

    pub async fn add_ice_candidate(
        &self,
        peer_uuid: &str,
        cand: RTCIceCandidateInit,
    ) -> Result<(), VdoError> {
        let peer = self
            .peers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(peer_uuid)
            .cloned();
        if let Some(peer) = peer {
            peer.add_ice_candidate(cand).await?;
        }
        Ok(())
    }

    pub async fn restart_ice(&self, peer_uuid: &str) -> Result<(), VdoError> {
        let peer = self
            .peers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(peer_uuid)
            .cloned();
        if let Some(peer) = peer {
            peer.restart_ice().await?;
        }
        Ok(())
    }

    pub async fn remove_peer(&self, peer_uuid: &str) {
        let peer = self
            .peers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(peer_uuid);
        self.signaling.untrack_peer(peer_uuid);
        if let Some(peer) = peer {
            peer.close().await;
        }
    }

    /// Non-blocking fan-out of an encoded video frame to all active viewer peers.
    pub fn push_video_frame(&self, frame: &VdoEncodedVideoFrame) {
        let duration = {
            let mut prev = self.prev_pts_us.lock().unwrap_or_else(|e| e.into_inner());
            let dur = if frame.duration_us > 0 {
                Duration::from_micros(frame.duration_us)
            } else if let Some(p) = *prev
                && frame.pts_us > p
            {
                Duration::from_micros(frame.pts_us - p)
            } else {
                Duration::from_micros(33_333)
            };
            *prev = Some(frame.pts_us);
            dur
        };
        let peers: Vec<Arc<PublisherPeer>> = self
            .peers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .cloned()
            .collect();
        for peer in peers {
            peer.push_video(frame.data.clone(), duration, frame.width, frame.height);
        }
    }

    /// Non-blocking fan-out of an Opus packet to all active viewer peers.
    pub fn push_opus_audio(&self, opus_packet: &Bytes, duration: Duration) {
        if !self.has_audio {
            return;
        }
        let dur = if duration.is_zero() {
            Duration::from_millis(20)
        } else {
            duration
        };
        let peers: Vec<Arc<PublisherPeer>> = self
            .peers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .cloned()
            .collect();
        for peer in peers {
            peer.push_audio(opus_packet.clone(), dur);
        }
    }

    pub fn has_peer(&self, peer_uuid: &str) -> bool {
        self.peers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(peer_uuid)
    }

    pub async fn close_all(&self) {
        let peers: Vec<(String, Arc<PublisherPeer>)> = self
            .peers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain()
            .collect();
        for (uuid, peer) in peers {
            self.signaling.untrack_peer(&uuid);
            let _ = self.signaling.send(OutboundSignalMessage::Bye {
                route: PeerRoute {
                    peer_uuid: uuid,
                    stream_id: Some(self.hashed_stream_id.clone()),
                    session: None,
                },
            });
            peer.close().await;
        }
    }
}
