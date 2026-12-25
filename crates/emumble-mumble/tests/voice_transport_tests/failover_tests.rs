use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use emumble_core::events::VoiceTransportKind;
use emumble_mumble::voice::opus_codec::OpusVoiceEncoder;
use mumble_client_protocol::version::MumbleVersion;
use mumble_client_protocol::voice::VoiceEvent;

use super::helpers::{connect_pipeline, tone_pcm, wait_for_transport};
use super::mock_server::{MockVoiceServer, ServerAction};

#[tokio::test]
async fn crypt_setup_resync_recovers_after_nonce_desync() {
    let server = MockVoiceServer::start(MumbleVersion::new(1, 5, 735)).await;
    let (handle, pipeline, mut voice_rx, fwd) = connect_pipeline(&server).await;

    wait_for_transport(
        &mut voice_rx,
        &pipeline,
        VoiceTransportKind::Udp,
        Duration::from_secs(4),
    )
    .await;

    server
        .actions_tx
        .send(ServerAction::DesyncServerEncryptNonce(300))
        .unwrap();
    let mut enc = OpusVoiceEncoder::new(20, 48_000, true, None).expect("enc");
    let mut opus = Vec::new();
    enc.encode_frame(&tone_pcm(), &mut opus).unwrap();
    server
        .actions_tx
        .send(ServerAction::SendUdpAudio {
            session: 12,
            seq: 0,
            opus: opus.clone(),
            is_last: false,
        })
        .unwrap();
    tokio::time::sleep(Duration::from_millis(150)).await;

    server
        .actions_tx
        .send(ServerAction::PushCryptSetupServerNonce)
        .unwrap();
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(pipeline.metrics().resync_count, 1);

    server
        .actions_tx
        .send(ServerAction::SendUdpAudio {
            session: 12,
            seq: 2,
            opus,
            is_last: true,
        })
        .unwrap();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    loop {
        let ev = tokio::time::timeout(
            deadline.saturating_duration_since(tokio::time::Instant::now()),
            voice_rx.recv(),
        )
        .await
        .expect("resync packet timeout")
        .expect("ev");
        if let VoiceEvent::Packet(pkt) = ev {
            assert_eq!(pkt.session, 12);
            assert_eq!(pkt.seq, 2);
            assert!(pkt.is_last);
            break;
        }
    }

    handle.disconnect();
    fwd.abort();
}

#[tokio::test]
async fn udp_block_falls_back_to_tcp_tunnel_and_recovers_to_udp() {
    let mut server = MockVoiceServer::start(MumbleVersion::new(1, 5, 735)).await;
    let (handle, pipeline, mut voice_rx, fwd) = connect_pipeline(&server).await;

    wait_for_transport(
        &mut voice_rx,
        &pipeline,
        VoiceTransportKind::Udp,
        Duration::from_secs(4),
    )
    .await;

    server.drop_udp.store(true, Ordering::Release);
    wait_for_transport(
        &mut voice_rx,
        &pipeline,
        VoiceTransportKind::TcpTunnel,
        Duration::from_secs(9),
    )
    .await;
    assert_eq!(pipeline.metrics().transport, VoiceTransportKind::TcpTunnel);

    pipeline
        .push_capture_pcm(&tone_pcm(), true)
        .expect("tx tcp");
    let got_tcp = tokio::time::timeout(Duration::from_secs(2), server.audio_rx.recv())
        .await
        .expect("tcp rx timeout")
        .expect("tcp audio");
    assert!(!got_tcp.via_udp);

    let mut enc = OpusVoiceEncoder::new(20, 48_000, true, None).expect("enc");
    let mut opus = Vec::new();
    enc.encode_frame(&tone_pcm(), &mut opus).unwrap();
    server
        .actions_tx
        .send(ServerAction::SendTunnelAudio {
            session: 21,
            seq: 0,
            opus,
            is_last: false,
        })
        .unwrap();
    let ev = tokio::time::timeout(Duration::from_secs(2), voice_rx.recv())
        .await
        .expect("tunnel rx timeout")
        .expect("ev");
    pipeline.ingest_voice_event(ev, Instant::now()).unwrap();

    server.drop_udp.store(false, Ordering::Release);
    wait_for_transport(
        &mut voice_rx,
        &pipeline,
        VoiceTransportKind::Udp,
        Duration::from_secs(6),
    )
    .await;
    assert_eq!(pipeline.metrics().transport, VoiceTransportKind::Udp);

    handle.disconnect();
    fwd.abort();
}
