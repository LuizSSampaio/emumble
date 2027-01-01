//! Media fan-out, peer queries, and teardown helpers for [`PublisherSession`].

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use bytes::Bytes;
use rtc::peer_connection::transport::RTCIceCandidateInit;

use super::PublisherSession;
use crate::live::VdoEncodedVideoFrame;
use crate::protocol::wire::{OutboundSignalMessage, PeerRoute};
use crate::traits::VdoError;
use crate::webrtc::publisher_peer::PublisherPeer;

impl PublisherSession {
    pub async fn add_ice_candidate(
        &self,
        peer_uuid: &str,
        cand: RTCIceCandidateInit,
        incoming_session: Option<&str>,
    ) -> Result<(), VdoError> {
        let peer = self
            .peers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(peer_uuid)
            .cloned();
        if let Some(peer) = peer {
            peer.add_ice_candidate(cand, incoming_session).await?;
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

    pub fn has_peer_session(&self, peer_uuid: &str, incoming_session: Option<&str>) -> bool {
        self.peers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(peer_uuid)
            .is_some_and(|peer| peer.matches_session(incoming_session))
    }

    pub fn peer_count(&self) -> usize {
        self.peers.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub async fn close_all(&self) {
        self.closed.store(true, Ordering::Release);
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
                    session: Some(peer.session_id().to_owned()),
                },
            });
            peer.close().await;
        }
    }
}
