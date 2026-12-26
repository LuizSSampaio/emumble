//! Multi-stream WebRTC inbound viewer session management.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use rtc::peer_connection::sdp::RTCSessionDescription;
use rtc::peer_connection::transport::RTCIceCandidateInit;

use super::config::WebRtcPeerConfig;
use super::viewer_peer::{ViewerPeer, ViewerPeerArgs};
use crate::live::{VdoInboundAudioSink, VdoInboundVideoSink};
use crate::protocol::sanitize::PasswordMode;
use crate::protocol::wire::{OutboundSignalMessage, PeerRoute};
use crate::signaling::SignalingClient;
use crate::traits::{VdoError, VdoVideoCodec, WebRtcMetrics};

/// Callback invoked when viewer peer telemetry updates.
pub type ViewerMetricsCb = Arc<dyn Fn(&str, WebRtcMetrics, String) + Send + Sync>;
/// Callback invoked when a viewer peer becomes active with negotiated codec/audio state.
pub type ViewerActiveCb = Arc<dyn Fn(&str, &str, Option<VdoVideoCodec>, bool) + Send + Sync>;
/// Callback invoked when a viewer peer closes (`stream_id`, `reason`).
pub type ViewerClosedCb = Arc<dyn Fn(&str, String) + Send + Sync>;

/// Callbacks and media sinks wired into a [`ViewerSession`].
pub struct ViewerObserver {
    pub video_sink: Arc<Mutex<Option<Arc<dyn VdoInboundVideoSink>>>>,
    pub audio_sink: Arc<Mutex<Option<Arc<dyn VdoInboundAudioSink>>>>,
    pub on_metrics: ViewerMetricsCb,
    pub on_active: ViewerActiveCb,
    pub on_peer_closed: ViewerClosedCb,
}

/// Configuration for constructing a [`ViewerSession`].
pub struct ViewerSessionArgs {
    pub raw_stream_id: String,
    pub hashed_stream_id: String,
    pub password_mode: PasswordMode,
    pub generation: u64,
    pub peer_cfg: WebRtcPeerConfig,
    pub signaling: SignalingClient,
    pub observer: Arc<ViewerObserver>,
}

/// Active inbound subscription session for one `stream_id`.
pub struct ViewerSession {
    pub raw_stream_id: String,
    pub hashed_stream_id: String,
    pub password_mode: PasswordMode,
    pub generation: u64,
    peer_cfg: WebRtcPeerConfig,
    signaling: SignalingClient,
    observer: Arc<ViewerObserver>,
    peer: Mutex<Option<Arc<ViewerPeer>>>,
    pending_ice: Mutex<Vec<(String, RTCIceCandidateInit)>>,
    offer_received: AtomicBool,
}

impl ViewerSession {
    pub fn new(args: ViewerSessionArgs) -> Self {
        Self {
            raw_stream_id: args.raw_stream_id,
            hashed_stream_id: args.hashed_stream_id,
            password_mode: args.password_mode,
            generation: args.generation,
            peer_cfg: args.peer_cfg,
            signaling: args.signaling,
            observer: args.observer,
            peer: Mutex::new(None),
            pending_ice: Mutex::new(Vec::new()),
            offer_received: AtomicBool::new(false),
        }
    }

    pub fn has_received_offer(&self) -> bool {
        self.offer_received.load(Ordering::Acquire)
    }

    pub async fn accept_offer(
        &self,
        peer_uuid: String,
        offer: RTCSessionDescription,
    ) -> Result<(), VdoError> {
        self.offer_received.store(true, Ordering::Release);
        let old = self.peer.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(prev) = old {
            self.signaling.untrack_peer(&prev.peer_uuid);
            prev.close().await;
        }

        let peer = ViewerPeer::start(ViewerPeerArgs {
            peer_uuid: peer_uuid.clone(),
            raw_stream_id: self.raw_stream_id.clone(),
            hashed_stream_id: self.hashed_stream_id.clone(),
            password_mode: self.password_mode.clone(),
            peer_cfg: &self.peer_cfg,
            signaling: self.signaling.clone(),
            observer: Arc::clone(&self.observer),
            offer,
        })
        .await?;

        self.signaling.track_peer(peer_uuid.clone());
        let queued: Vec<(String, RTCIceCandidateInit)> =
            std::mem::take(&mut *self.pending_ice.lock().unwrap_or_else(|e| e.into_inner()));
        for (p_uuid, cand) in queued {
            if p_uuid == peer_uuid {
                let _ = peer.ice_buffer.push_or_apply(&peer.pc, cand).await;
            }
        }
        *self.peer.lock().unwrap_or_else(|e| e.into_inner()) = Some(peer);
        Ok(())
    }

    pub async fn add_ice_candidate(
        &self,
        peer_uuid: &str,
        cand: RTCIceCandidateInit,
    ) -> Result<(), VdoError> {
        let peer = self.peer.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(peer) = peer {
            if peer.peer_uuid == peer_uuid {
                peer.ice_buffer.push_or_apply(&peer.pc, cand).await?;
            }
        } else {
            self.pending_ice
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push((peer_uuid.to_owned(), cand));
        }
        Ok(())
    }

    pub fn matches_peer(&self, peer_uuid: &str) -> bool {
        self.peer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .is_some_and(|p| p.peer_uuid == peer_uuid)
    }

    pub async fn close(&self) {
        let peer = self.peer.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(peer) = peer {
            self.signaling.untrack_peer(&peer.peer_uuid);
            let _ = self.signaling.send(OutboundSignalMessage::Bye {
                route: PeerRoute {
                    peer_uuid: peer.peer_uuid.clone(),
                    stream_id: Some(self.hashed_stream_id.clone()),
                    session: None,
                },
            });
            peer.close().await;
        }
    }
}
