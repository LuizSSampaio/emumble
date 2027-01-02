//! Integration test for session actions, events, voice pipeline wiring, and `UserRemove` cleanup.

use std::sync::Arc;
use std::time::{Duration, Instant};

use emumble_core::config::audio::AudioSettings;
use emumble_core::events::{
    AppEvent, BackendCommand, ChatTarget, ConnectionPhase, NoopUiWaker, VoiceTransportKind,
};
use emumble_mumble::voice::{OPUS_SAMPLE_RATE_HZ, SAMPLES_PER_20MS, SpeakerPcmFrame};
use emumble_mumble::{
    InMemoryTofuStore, LiveMumbleClient, LiveMumbleConfig, MumbleClient, MumbleConnectRequest,
    NoopClientIdentityProvider, TofuTrustStore,
};
use mumble_client_protocol::framing::MessageType;
use mumble_client_protocol::proto;
use prost::Message;
use tokio::sync::mpsc;

use crate::mock_server::MockMumbleServer;
use crate::ocb2::echo_tunnel_as_speaker;

fn tone_pcm() -> Vec<f32> {
    (0..SAMPLES_PER_20MS)
        .map(|i| {
            (2.0 * std::f32::consts::PI * 440.0 * (i as f32) / OPUS_SAMPLE_RATE_HZ as f32).sin()
                * 0.25
        })
        .collect()
}

#[tokio::test]
async fn session_roundtrip_voice_wiring_and_user_remove_cleanup() {
    let server = Arc::new(MockMumbleServer::start_live(None).await);
    let endpoint = server.endpoint();
    let store = Arc::new(InMemoryTofuStore::new());
    store
        .trust_or_replace(&endpoint, &server.cert_details.to_summary())
        .unwrap();

    // Verify UDP ping query works via LiveMumbleClient::ping_server
    let (tx, mut rx) = mpsc::unbounded_channel();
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

    let ping = client
        .ping_server(endpoint.clone())
        .await
        .expect("udp ping");
    assert_eq!(ping.users, 3);
    assert_eq!(ping.max_users, 32);
    assert_eq!(ping.allowed_bandwidth, 96_000);

    let srv_task = tokio::spawn({
        let server = Arc::clone(&server);
        async move {
            let mut conn = server.accept_tls().await.unwrap();
            conn.complete_login(&server, 7, 72_000, "<b>Welcome</b>")
                .await;

            // Add another user (session 99) and channel 1
            conn.send_msg(
                MessageType::ChannelState,
                &proto::ChannelState {
                    channel_id: Some(1),
                    parent: Some(0),
                    name: Some("VoiceRoom".to_owned()),
                    ..Default::default()
                },
            )
            .await;
            conn.send_msg(
                MessageType::UserState,
                &proto::UserState {
                    session: Some(99),
                    name: Some("speaker99".to_owned()),
                    channel_id: Some(0),
                    ..Default::default()
                },
            )
            .await;

            // Expect JoinChannel(1), SetSelfMute(true), SetSelfMute(false), TextMessage
            let f1 = conn.recv_non_ping().await.unwrap();
            assert_eq!(f1.kind, MessageType::UserState as u16);
            let u1 = proto::UserState::decode(f1.payload).unwrap();
            assert_eq!(u1.channel_id, Some(1));

            let f2 = conn.recv_non_ping().await.unwrap();
            let u2 = proto::UserState::decode(f2.payload).unwrap();
            assert_eq!(u2.self_mute, Some(true));

            let f3 = conn.recv_non_ping().await.unwrap();
            let u3 = proto::UserState::decode(f3.payload).unwrap();
            assert_eq!(u3.self_mute, Some(false));

            let f4 = conn.recv_non_ping().await.unwrap();
            assert_eq!(f4.kind, MessageType::TextMessage as u16);
            let txt = proto::TextMessage::decode(f4.payload).unwrap();
            assert_eq!(txt.message, "hello team");
            conn.send_msg(
                MessageType::TextMessage,
                &proto::TextMessage {
                    actor: Some(99),
                    channel_id: vec![1],
                    message: "<b>hi</b><script>xss()</script>".to_owned(),
                    ..Default::default()
                },
            )
            .await;

            // ServerConfig updates max_bandwidth -> reflected in voice pipeline bitrate
            conn.send_msg(
                MessageType::ServerConfig,
                &proto::ServerConfig {
                    max_bandwidth: Some(48_000),
                    allow_html: Some(true),
                    message_length: Some(500),
                    ..Default::default()
                },
            )
            .await;

            // Echo any UdpTunnel voice back as speaker 99 (or UDP loop already echoes UDP)
            while let Some(frame) = conn.recv_non_ping().await {
                if frame.kind == MessageType::UdpTunnel as u16
                    && let Some(echo) = echo_tunnel_as_speaker(&frame.payload, 99)
                {
                    conn.send_raw_tunnel(echo).await;
                }
                if frame.kind == MessageType::PermissionQuery as u16 {
                    // Client signals it decoded speaker 99 audio -> remove speaker 99
                    conn.send_msg(
                        MessageType::UserRemove,
                        &proto::UserRemove {
                            session: 99,
                            actor: Some(0),
                            reason: Some("left".to_owned()),
                            ban: Some(false),
                            ..Default::default()
                        },
                    )
                    .await;
                    break;
                }
            }
            let _ = conn.recv_frame().await;
        }
    });

    client
        .connect(MumbleConnectRequest::new(endpoint, "alice"))
        .await
        .unwrap();
    assert_eq!(client.phase(), ConnectionPhase::Connected);

    // Send session commands via typed methods + dispatch_session_command
    client.join_channel(1).unwrap();
    client.set_self_mute(true).unwrap();
    assert!(client.voice_pipeline().self_mute());
    client
        .dispatch_session_command(&BackendCommand::SetSelfMute(false))
        .unwrap();
    assert!(!client.voice_pipeline().self_mute());

    client
        .send_text_message(
            &ChatTarget {
                channels: vec![1],
                ..Default::default()
            },
            "hello team",
        )
        .unwrap();

    // Wait for sanitized TextMessage + ServerConfigUpdated(48_000) + VoiceTransportChanged(Udp) + VoiceLinkMetrics
    let mut saw_text = false;
    let mut saw_bw = false;
    let mut saw_udp = false;
    let mut saw_metrics = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(4);
    while !(saw_text && saw_bw && saw_udp && saw_metrics) {
        let remain = deadline.saturating_duration_since(tokio::time::Instant::now());
        assert!(
            !remain.is_zero(),
            "missing events: text={saw_text} bw={saw_bw} udp={saw_udp} metrics={saw_metrics}"
        );
        match tokio::time::timeout(remain, rx.recv())
            .await
            .unwrap()
            .unwrap()
        {
            AppEvent::TextMessageReceived(msg) => {
                assert_eq!(msg.html, "<b>hi</b>");
                saw_text = true;
            }
            AppEvent::ServerConfigUpdated(cfg) if cfg.max_bandwidth == Some(48_000) => {
                // 48_000 - 28_800 (20ms overhead) = 19_200 bps
                assert_eq!(client.voice_pipeline().effective_bitrate_bps(), 19_200);
                saw_bw = true;
            }
            AppEvent::VoiceTransportChanged(VoiceTransportKind::Udp) => {
                saw_udp = true;
            }
            AppEvent::VoiceLinkMetrics(_) => {
                saw_metrics = true;
            }
            _ => {}
        }
    }

    // Push capture PCM over live UDP OCB2 transport -> server echoes as speaker 99
    client.push_capture_pcm(&tone_pcm(), true).unwrap();
    let mut pcm_out: Vec<SpeakerPcmFrame> = Vec::new();
    let wait_audio_deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let tr = client.pull_playback_pcm(&mut pcm_out, Instant::now());
        if tr.contains(&(99, true)) {
            break;
        }
        assert!(
            Instant::now() < wait_audio_deadline,
            "timed out waiting for echoed speaker 99 audio"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(!pcm_out.is_empty());

    // Trigger UserRemove(99) via PermissionQuery sentinel and verify SpeakerVoiceState(99, false)
    client.query_permissions(99).unwrap();
    let mut saw_user_remove = false;
    let mut saw_speaker_stop = false;
    let cleanup_deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while !(saw_user_remove && saw_speaker_stop) {
        let remain = cleanup_deadline.saturating_duration_since(tokio::time::Instant::now());
        assert!(
            !remain.is_zero(),
            "timed out waiting for UserRemove cleanup"
        );
        match tokio::time::timeout(remain, rx.recv())
            .await
            .unwrap()
            .unwrap()
        {
            AppEvent::UserRemoved { session: 99, .. } => saw_user_remove = true,
            AppEvent::SpeakerVoiceState {
                session: 99,
                speaking: false,
            } => saw_speaker_stop = true,
            _ => {}
        }
    }

    client.disconnect().await.unwrap();
    srv_task.await.unwrap();
}
