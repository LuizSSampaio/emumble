use std::time::{Duration, Instant};

use emumble_core::events::VoiceTransportKind;
use emumble_mumble::voice::jitter::SpeakerPcmFrame;
use emumble_mumble::voice::opus_codec::{OpusVoiceEncoder, SAMPLES_PER_20MS};
use mumble_client_protocol::version::MumbleVersion;
use mumble_client_protocol::voice::VoiceEvent;

use super::aes_ocb2::{ocb_decrypt, ocb_encrypt};
use super::aes128::Aes128Test;
use super::helpers::{connect_pipeline, tone_pcm, wait_for_transport};
use super::mock_server::{MockVoiceServer, ServerAction};

#[test]
fn ocb2_known_vector_matches_mumble_spec() {
    let key = [
        0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x0e,
        0x0f,
    ];
    let cipher = Aes128Test::new(key);
    let src: Vec<u8> = (0..40).collect();
    let mut enc = [0u8; 40];
    let tag = ocb_encrypt(&cipher, &src, &mut enc, &key);
    assert_eq!(
        tag,
        [
            0x9D, 0xB0, 0xCD, 0xF8, 0x80, 0xF7, 0x3E, 0x3E, 0x10, 0xD4, 0xEB, 0x32, 0x17, 0x76,
            0x66, 0x88
        ]
    );
    let mut dec = [0u8; 40];
    let (dtag, ok) = ocb_decrypt(&cipher, &enc, &mut dec, &key);
    assert!(ok);
    assert_eq!(dtag, tag);
    assert_eq!(dec, src.as_slice());
}

#[tokio::test]
async fn ocb2_roundtrip_xexstar_tamper_replay_for_proto_and_legacy() {
    for version in [MumbleVersion::new(1, 5, 735), MumbleVersion::new(1, 4, 287)] {
        let mut server = MockVoiceServer::start(version).await;
        let (handle, pipeline, mut voice_rx, fwd) = connect_pipeline(&server).await;

        wait_for_transport(
            &mut voice_rx,
            &pipeline,
            VoiceTransportKind::Udp,
            Duration::from_secs(4),
        )
        .await;

        pipeline.set_active_target(5);
        pipeline.push_capture_pcm(&tone_pcm(), true).expect("tx");
        let got = tokio::time::timeout(Duration::from_secs(2), server.audio_rx.recv())
            .await
            .expect("audio timeout")
            .expect("audio");
        assert!(got.via_udp);
        assert_eq!(got.target, 5);
        assert!(!got.opus_data.is_empty());

        let mut enc = OpusVoiceEncoder::new(20, 48_000, true, None).expect("enc");
        let mut opus_bytes = Vec::new();
        enc.encode_frame(&tone_pcm(), &mut opus_bytes)
            .expect("encode");
        server
            .actions_tx
            .send(ServerAction::SendUdpAudio {
                session: 9,
                seq: 0,
                opus: opus_bytes,
                is_last: false,
            })
            .unwrap();

        let ev = tokio::time::timeout(Duration::from_secs(2), voice_rx.recv())
            .await
            .expect("rx timeout")
            .expect("rx");
        pipeline.ingest_voice_event(ev, Instant::now()).unwrap();
        let mut pcm_out: Vec<SpeakerPcmFrame> = Vec::new();
        let tr = pipeline.pull_playback_pcm(&mut pcm_out, Instant::now());
        assert_eq!(tr, vec![(9, true)]);
        assert_eq!(pcm_out.len(), 1);
        assert_eq!(pcm_out[0].pcm.len(), SAMPLES_PER_20MS);

        server
            .actions_tx
            .send(ServerAction::SendTamperedAndReplayUdp)
            .unwrap();
        server
            .actions_tx
            .send(ServerAction::SendXexStarUdp)
            .unwrap();
        tokio::time::sleep(Duration::from_millis(250)).await;
        while let Ok(ev) = voice_rx.try_recv() {
            if let VoiceEvent::Packet(_) = ev {
                panic!("tampered/replayed/XEX* packet must not produce VoicePacket");
            }
        }

        handle.disconnect();
        fwd.abort();
    }
}
