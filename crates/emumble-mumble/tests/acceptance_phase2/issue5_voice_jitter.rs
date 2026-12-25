//! Acceptance tests for Issue #5: OCB2-AES128 UDP/UDPTunnel voice, TX suppression, and cleanup.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use emumble_core::events::{AppEvent, VoiceTransportKind};
use emumble_mumble::voice::SAMPLES_PER_20MS;
use emumble_mumble::voice::SpeakerPcmFrame;
use emumble_mumble::{
    InMemoryTofuStore, MumbleClient, MumbleConnectRequest, NoopClientIdentityProvider,
    TofuTrustStore,
};
use mumble_client_protocol::framing::MessageType;
use mumble_client_protocol::proto;

use super::harness::{make_client, tone_pcm};
use super::mock_server::MockMumbleServer;
use super::ocb2::echo_tunnel_as_speaker;

#[tokio::test]
async fn live_ocb2_udp_voice_mute_deaf_suppression_and_user_remove_cleanup() {
    let server = Arc::new(MockMumbleServer::start(None).await);
    let endpoint = server.endpoint();
    let store = Arc::new(InMemoryTofuStore::new());
    store
        .trust_or_replace(&endpoint, &server.cert_details.to_summary())
        .unwrap();
    let (client, mut rx) = make_client(store, Arc::new(NoopClientIdentityProvider));

    let srv = tokio::spawn({
        let server = Arc::clone(&server);
        async move {
            let mut conn = server.accept_tls().await.unwrap();
            conn.complete_login(&server, 1, 72_000, "voice").await;
            conn.send_msg(
                MessageType::UserState,
                &proto::UserState {
                    session: Some(55),
                    name: Some("peer55".to_owned()),
                    channel_id: Some(0),
                    ..Default::default()
                },
            )
            .await;

            while let Some(f) = conn.recv_non_ping().await {
                if f.kind == MessageType::PermissionQuery as u16 {
                    conn.send_msg(
                        MessageType::UserRemove,
                        &proto::UserRemove {
                            session: 55,
                            actor: Some(0),
                            reason: Some("gone".to_owned()),
                            ban: Some(false),
                            ban_certificate: None,
                            ban_ip: None,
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

    // Wait for UDP transport promotion
    let deadline = tokio::time::Instant::now() + Duration::from_secs(4);
    loop {
        let rem = deadline.saturating_duration_since(tokio::time::Instant::now());
        let ev = tokio::time::timeout(rem, rx.recv()).await.unwrap().unwrap();
        if matches!(ev, AppEvent::VoiceTransportChanged(VoiceTransportKind::Udp)) {
            break;
        }
    }

    // 1. Push PCM -> OCB2 UDP -> server decrypts & echoes as speaker 55 -> pull PCM
    client.push_capture_pcm(&tone_pcm(), true).unwrap();
    let echoed = tokio::time::timeout(Duration::from_secs(2), async {
        server.udp_audio_rx.lock().await.recv().await
    })
    .await
    .expect("server UDP audio timeout")
    .expect("audio");
    assert!(!echoed.opus_data.is_empty());

    let mut pcm_out: Vec<SpeakerPcmFrame> = Vec::new();
    let play_deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let tr = client.pull_playback_pcm(&mut pcm_out, Instant::now());
        if tr.contains(&(55, true)) {
            break;
        }
        assert!(
            Instant::now() < play_deadline,
            "speaker 55 playback timeout"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(!pcm_out.is_empty());

    // 2. self_mute and self_deaf suppress TX (and self_deaf suppresses RX)
    client.set_self_mute(true).unwrap();
    tokio::time::sleep(Duration::from_millis(40)).await;
    while server.udp_audio_rx.lock().await.try_recv().is_ok() {}
    client.push_capture_pcm(&tone_pcm(), true).unwrap();
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(server.udp_audio_rx.lock().await.try_recv().is_err());

    client.set_self_mute(false).unwrap();
    client.set_self_deaf(true).unwrap();
    client.push_capture_pcm(&tone_pcm(), true).unwrap();
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(server.udp_audio_rx.lock().await.try_recv().is_err());
    client.set_self_deaf(false).unwrap();

    // 3. Re-trigger speaking, then UserRemove(55) emits SpeakerVoiceState(55, false)
    client.push_capture_pcm(&tone_pcm(), true).unwrap();
    tokio::time::sleep(Duration::from_millis(80)).await;
    let _ = client.pull_playback_pcm(&mut pcm_out, Instant::now());

    client.query_permissions(55).unwrap();
    let (mut saw_rm, mut saw_stop) = (false, false);
    let rm_deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while !(saw_rm && saw_stop) {
        let rem = rm_deadline.saturating_duration_since(tokio::time::Instant::now());
        match tokio::time::timeout(rem, rx.recv()).await.unwrap().unwrap() {
            AppEvent::UserRemoved { session: 55, .. } => saw_rm = true,
            AppEvent::SpeakerVoiceState {
                session: 55,
                speaking: false,
            } => saw_stop = true,
            _ => {}
        }
    }

    client.disconnect().await.unwrap();
    srv.await.unwrap();
}

#[tokio::test]
async fn blocked_udp_uses_tcp_udptunnel_end_to_end() {
    let server = Arc::new(MockMumbleServer::start(None).await);
    server.drop_udp.store(true, Ordering::Release);
    let endpoint = server.endpoint();
    let store = Arc::new(InMemoryTofuStore::new());
    store
        .trust_or_replace(&endpoint, &server.cert_details.to_summary())
        .unwrap();
    let (client, _rx) = make_client(store, Arc::new(NoopClientIdentityProvider));

    let srv = tokio::spawn({
        let server = Arc::clone(&server);
        async move {
            let mut conn = server.accept_tls().await.unwrap();
            conn.complete_login(&server, 1, 72_000, "tunnel").await;
            while let Some(f) = conn.recv_non_ping().await {
                if f.kind == MessageType::UdpTunnel as u16
                    && let Some(echo) = echo_tunnel_as_speaker(&f.payload, 77)
                {
                    conn.send_raw_tunnel(echo).await;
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
    assert_eq!(
        client.voice_metrics().transport,
        VoiceTransportKind::TcpTunnel
    );

    client.push_capture_pcm(&tone_pcm(), true).unwrap();
    let mut pcm_out: Vec<SpeakerPcmFrame> = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        let tr = client.pull_playback_pcm(&mut pcm_out, Instant::now());
        if tr.contains(&(77, true)) {
            break;
        }
        assert!(Instant::now() < deadline, "UDPTunnel playback timeout");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(pcm_out[0].pcm.len(), SAMPLES_PER_20MS);
    assert_eq!(
        client.voice_metrics().transport,
        VoiceTransportKind::TcpTunnel
    );

    client.disconnect().await.unwrap();
    srv.await.unwrap();
}
