use std::collections::BTreeSet;
use std::time::Duration;

use crate::protocol::OutboundSignalMessage;
use crate::traits::VdoSignalingState;

/// Bounded exponential reconnect backoff policy for signaling WebSocket connections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReconnectPolicy {
    pub initial_delay_ms: u64,
    pub max_delay_ms: u64,
    pub max_attempts: u32,
}

impl Default for ReconnectPolicy {
    fn default() -> Self {
        Self {
            initial_delay_ms: 1_000,
            max_delay_ms: 16_000,
            max_attempts: 8,
        }
    }
}

impl ReconnectPolicy {
    /// Returns whether another reconnect attempt is permitted for zero-based `attempt`.
    pub fn can_retry(&self, attempt: u32) -> bool {
        attempt < self.max_attempts
    }

    /// Computes bounded exponential backoff duration for zero-based `attempt`.
    pub fn backoff_for_attempt(&self, attempt: u32) -> Duration {
        let shift = attempt.min(16);
        let factor = 1u64.checked_shl(shift).unwrap_or(u64::MAX);
        let ms = self
            .initial_delay_ms
            .saturating_mul(factor)
            .min(self.max_delay_ms);
        Duration::from_millis(ms)
    }
}

/// Generation-token-guarded intent state so stopped streams/rooms are never replayed.
#[derive(Debug, Default)]
pub struct IntentRegistry {
    generation: u64,
    stopped: bool,
    pub state: VdoSignalingState,
    joined_room: Option<(String, bool, Option<String>)>,
    published_streams: BTreeSet<String>,
    subscribed_streams: BTreeSet<String>,
    known_peers: BTreeSet<String>,
}

impl IntentRegistry {
    pub fn begin_session(&mut self) -> u64 {
        self.generation = self.generation.saturating_add(1);
        self.stopped = false;
        self.generation
    }

    pub fn bump_generation_and_stop(&mut self) -> u64 {
        self.generation = self.generation.saturating_add(1);
        self.stopped = true;
        self.joined_room = None;
        self.published_streams.clear();
        self.subscribed_streams.clear();
        self.generation
    }

    pub fn is_active(&self, generation: u64) -> bool {
        !self.stopped && self.generation == generation
    }

    pub fn set_room(&mut self, room_id: String, claim: bool, stream_id: Option<String>) {
        self.joined_room = Some((room_id, claim, stream_id));
    }

    pub fn clear_room(&mut self) {
        self.joined_room = None;
    }

    pub fn add_publish(&mut self, stream_id: String) {
        self.published_streams.insert(stream_id);
    }

    pub fn remove_publish(&mut self, stream_id: &str) {
        self.published_streams.remove(stream_id);
    }

    pub fn add_subscribe(&mut self, stream_id: String) {
        self.subscribed_streams.insert(stream_id);
    }

    pub fn remove_subscribe(&mut self, stream_id: &str) {
        self.subscribed_streams.remove(stream_id);
    }

    pub fn track_peer(&mut self, peer_uuid: String) {
        self.known_peers.insert(peer_uuid);
    }

    pub fn untrack_peer(&mut self, peer_uuid: &str) {
        self.known_peers.remove(peer_uuid);
    }

    pub fn take_known_peers(&mut self) -> Vec<String> {
        std::mem::take(&mut self.known_peers).into_iter().collect()
    }

    pub fn replay_messages(&self, generation: u64) -> Vec<OutboundSignalMessage> {
        if !self.is_active(generation) {
            return Vec::new();
        }
        let mut msgs = Vec::new();
        if let Some((room_id, claim, stream_id)) = &self.joined_room {
            msgs.push(OutboundSignalMessage::JoinRoom {
                room_id: room_id.clone(),
                claim: *claim,
                stream_id: stream_id.clone(),
            });
        }
        for stream_id in &self.published_streams {
            msgs.push(OutboundSignalMessage::Seed {
                stream_id: stream_id.clone(),
            });
        }
        for stream_id in &self.subscribed_streams {
            msgs.push(OutboundSignalMessage::Play {
                stream_id: stream_id.clone(),
            });
        }
        msgs
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use serde_json::json;
    use tokio::sync::broadcast;

    use super::*;
    use crate::protocol::{
        DEFAULT_SALT, InboundSignalMessage, PasswordMode, PeerPayload, PeerRoute,
        decode_peer_payload, encode_peer_payload, hash_room_for_mode, hash_stream_id_for_mode,
    };
    use crate::signal_server::SignalServer;
    use crate::signaling::{SignalingClient, SignalingEvent};

    async fn next_msg(rx: &mut broadcast::Receiver<SignalingEvent>) -> InboundSignalMessage {
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                if let Ok(SignalingEvent::Message(msg)) = rx.recv().await {
                    return msg;
                }
            }
        })
        .await
        .expect("timed out waiting for signaling message")
    }

    #[test]
    fn backoff_and_generation_guard() {
        let policy = ReconnectPolicy::default();
        assert_eq!(policy.backoff_for_attempt(0), Duration::from_secs(1));
        assert_eq!(policy.backoff_for_attempt(4), Duration::from_secs(16));
        assert_eq!(policy.backoff_for_attempt(10), Duration::from_secs(16));
        assert!(policy.can_retry(7));
        assert!(!policy.can_retry(8));

        let mut reg = IntentRegistry::default();
        let g = reg.begin_session();
        reg.set_room("room1".into(), false, None);
        reg.add_publish("s1".into());
        reg.add_subscribe("s2".into());
        assert_eq!(reg.replay_messages(g).len(), 3);
        reg.remove_publish("s1");
        assert_eq!(reg.replay_messages(g).len(), 2);
        reg.bump_generation_and_stop();
        assert!(!reg.is_active(g));
        assert!(reg.replay_messages(g).is_empty());
    }

    #[tokio::test]
    async fn signal_server_and_client_routed_wss2_flow() {
        let server = SignalServer::bind("127.0.0.1:0").await.unwrap();
        let mode = PasswordMode::Custom("hunter2".into());
        let room = hash_room_for_mode("Room_1", &mode, DEFAULT_SALT);
        let stream = hash_stream_id_for_mode("cam1", &mode, DEFAULT_SALT);

        let (pub_cli, mut pub_rx) = SignalingClient::connect(
            server.url(),
            Duration::from_secs(2),
            ReconnectPolicy::default(),
        )
        .await
        .unwrap();
        let (view_cli, mut view_rx) = SignalingClient::connect(
            server.url(),
            Duration::from_secs(2),
            ReconnectPolicy::default(),
        )
        .await
        .unwrap();

        pub_cli.join_room(room.clone(), false, None).unwrap();
        assert!(matches!(
            next_msg(&mut pub_rx).await,
            InboundSignalMessage::JoinRoom { .. }
        ));

        view_cli.join_room(room, false, None).unwrap();
        assert!(matches!(
            next_msg(&mut view_rx).await,
            InboundSignalMessage::JoinRoom { .. }
        ));
        assert!(matches!(
            next_msg(&mut pub_rx).await,
            InboundSignalMessage::SomeoneJoined { .. }
        ));

        pub_cli.seed_stream(stream.clone()).unwrap();
        match next_msg(&mut view_rx).await {
            InboundSignalMessage::VideoAddedToRoom { stream_id, .. } => {
                assert_eq!(stream_id, stream)
            }
            other => panic!("expected VideoAddedToRoom, got {other:?}"),
        }

        view_cli.play_stream(stream.clone()).unwrap();
        let viewer_uuid = match next_msg(&mut pub_rx).await {
            InboundSignalMessage::OfferSdp { route } => route.peer_uuid,
            other => panic!("expected OfferSdp, got {other:?}"),
        };

        let sdp = json!({"type": "offer", "sdp": "v=0"});
        let (ct, iv) = encode_peer_payload(&sdp, &mode, DEFAULT_SALT).unwrap();
        pub_cli
            .send(OutboundSignalMessage::Description {
                route: PeerRoute {
                    peer_uuid: viewer_uuid,
                    stream_id: Some(stream),
                    session: None,
                },
                payload: PeerPayload {
                    data: ct,
                    vector: iv,
                    kind: Some("offer".into()),
                },
            })
            .unwrap();

        match next_msg(&mut view_rx).await {
            InboundSignalMessage::Description { route, payload } => {
                pub_cli.track_peer(route.peer_uuid);
                let dec = decode_peer_payload(
                    &payload.data,
                    payload.vector.as_deref(),
                    &mode,
                    DEFAULT_SALT,
                )
                .unwrap();
                assert_eq!(dec, sdp);
            }
            other => panic!("expected Description, got {other:?}"),
        }

        pub_cli.disconnect().await;
        assert_eq!(pub_cli.state(), VdoSignalingState::Disconnected);
        assert!(matches!(
            next_msg(&mut view_rx).await,
            InboundSignalMessage::Bye { .. }
        ));

        view_cli.disconnect().await;
        server.shutdown().await;
    }
}
