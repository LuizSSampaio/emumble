//! Regression test: undeafening must restore the microphone on both the server wire and local pipeline.

use std::sync::Arc;
use std::time::Duration;

use emumble_core::config::audio::AudioSettings;
use emumble_core::events::{ConnectionPhase, NoopUiWaker};
use emumble_mumble::{
    InMemoryTofuStore, LiveMumbleClient, LiveMumbleConfig, MumbleClient, MumbleConnectRequest,
    NoopClientIdentityProvider, TofuTrustStore,
};
use mumble_client_protocol::framing::MessageType;
use mumble_client_protocol::proto;
use prost::Message;
use tokio::sync::mpsc;

use crate::mock_server::MockMumbleServer;

#[tokio::test]
async fn undeafen_clears_server_and_local_self_mute() {
    let server = Arc::new(MockMumbleServer::start_live(None).await);
    let endpoint = server.endpoint();
    let store = Arc::new(InMemoryTofuStore::new());
    store
        .trust_or_replace(&endpoint, &server.cert_details.to_summary())
        .unwrap();

    let (tx, _rx) = mpsc::unbounded_channel();
    let client = LiveMumbleClient::new(
        store,
        Arc::new(NoopClientIdentityProvider),
        tx,
        Arc::new(NoopUiWaker),
        LiveMumbleConfig {
            connect_timeout: Duration::from_secs(3),
            ping_timeout: Duration::from_secs(1),
            metrics_interval: Duration::from_millis(80),
            reconnect_backoff: vec![Duration::from_millis(20)],
            audio_settings: AudioSettings::default(),
            jitter_target_ms: 20,
        },
    )
    .unwrap();

    let srv_task = tokio::spawn({
        let server = Arc::clone(&server);
        async move {
            let mut conn = server.accept_tls().await.unwrap();
            conn.complete_login(&server, 7, 72_000, "<b>Welcome</b>")
                .await;

            let deaf = conn.recv_non_ping().await.unwrap();
            assert_eq!(deaf.kind, MessageType::UserState as u16);
            let deaf = proto::UserState::decode(deaf.payload).unwrap();
            assert_eq!(deaf.self_deaf, Some(true));
            assert_eq!(deaf.self_mute, Some(true));

            let undeaf = conn.recv_non_ping().await.unwrap();
            assert_eq!(undeaf.kind, MessageType::UserState as u16);
            let undeaf = proto::UserState::decode(undeaf.payload).unwrap();
            assert_eq!(undeaf.self_deaf, Some(false));

            let unmute = conn.recv_non_ping().await.unwrap();
            assert_eq!(unmute.kind, MessageType::UserState as u16);
            let unmute = proto::UserState::decode(unmute.payload).unwrap();
            assert_eq!(unmute.self_mute, Some(false));
        }
    });

    client
        .connect(MumbleConnectRequest::new(endpoint, "alice"))
        .await
        .unwrap();
    assert_eq!(client.phase(), ConnectionPhase::Connected);

    client.set_self_deaf(true).unwrap();
    assert!(client.voice_pipeline().self_deaf());
    assert!(client.voice_pipeline().self_mute());

    client.set_self_deaf(false).unwrap();
    assert!(!client.voice_pipeline().self_deaf());
    assert!(!client.voice_pipeline().self_mute());

    client.disconnect().await.unwrap();
    srv_task.await.unwrap();
}
