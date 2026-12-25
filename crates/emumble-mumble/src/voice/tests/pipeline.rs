use std::time::{Duration, Instant};

use emumble_core::config::audio::AudioSettings;
use mumble_client_protocol::voice::{OutgoingAudio, Transport, VOICE_TARGET_MAX, VoicePacket};
use tokio::sync::mpsc;

use crate::voice::jitter::SpeakerPcmFrame;
use crate::voice::opus_codec::{OPUS_SAMPLE_RATE_HZ, SAMPLES_PER_10MS, SAMPLES_PER_20MS};
use crate::voice::transport::{LiveVoicePipeline, VoicePipelineConfig};

fn tone_pcm(samples: usize) -> Vec<f32> {
    (0..samples)
        .map(|i| {
            (2.0 * std::f32::consts::PI * 440.0 * (i as f32) / OPUS_SAMPLE_RATE_HZ as f32).sin()
                * 0.25
        })
        .collect()
}

#[test]
fn pipeline_capture_playback_and_mute_deaf_suppression() {
    let pipeline = LiveVoicePipeline::new(VoicePipelineConfig {
        jitter_target_ms: 20,
        ..VoicePipelineConfig::default()
    })
    .expect("pipeline");

    // Debug must never expose OCB2 key material
    let dbg = format!("{pipeline:?}");
    assert!(dbg.contains("[REDACTED]"));

    let (tap_tx, mut tap_rx) = mpsc::unbounded_channel::<OutgoingAudio>();
    pipeline.set_outgoing_tap(Some(tap_tx));
    pipeline.set_active_target(7);
    assert_eq!(pipeline.active_target(), 7);

    // TX capture produces whisper target 7, 20 ms stride (frames = 2)
    let pcm = tone_pcm(SAMPLES_PER_20MS);
    pipeline.push_capture_pcm(&pcm, true).expect("tx 1");
    let pkt1 = tap_rx.try_recv().expect("pkt1");
    assert_eq!(pkt1.target, 7);
    assert_eq!(pkt1.frames, 2);
    assert!(!pkt1.is_last);

    // self_mute suppresses TX and immediately emits is_last terminator
    pipeline.set_self_mute(true);
    let term = tap_rx.try_recv().expect("mute terminator");
    assert!(term.is_last);
    pipeline.push_capture_pcm(&pcm, true).expect("suppressed");
    assert!(tap_rx.try_recv().is_err());

    // Unmute, speak, then self_deaf suppresses TX + emits terminator
    pipeline.set_self_mute(false);
    pipeline.push_capture_pcm(&pcm, true).expect("tx 2");
    let pkt2 = tap_rx.try_recv().expect("pkt2");
    assert!(!pkt2.is_last);
    pipeline.set_self_deaf(true);
    let term2 = tap_rx.try_recv().expect("deaf terminator");
    assert!(term2.is_last);
    pipeline
        .push_capture_pcm(&pcm, true)
        .expect("deaf suppressed");
    assert!(tap_rx.try_recv().is_err());

    // Undeafen for RX test
    pipeline.set_self_deaf(false);
    let t0 = Instant::now();
    pipeline
        .ingest_voice_packet(
            VoicePacket {
                session: 42,
                seq: 0,
                payload: pkt1.payload,
                is_last: false,
                via_listener: false,
                whisper: None,
                positional: None,
                transport: Transport::Udp,
            },
            t0,
        )
        .expect("ingest");

    let mut out: Vec<SpeakerPcmFrame> = Vec::new();
    let tr = pipeline.pull_playback_pcm(&mut out, t0);
    assert_eq!(tr, vec![(42, true)]);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].session_id, 42);
    assert_eq!(out[0].pcm.len(), SAMPLES_PER_20MS);

    // Enabling self_deaf drains active speakers and emits (42, false) with empty/silent output
    pipeline.set_self_deaf(true);
    let tr_deaf = pipeline.pull_playback_pcm(&mut out, t0 + Duration::from_millis(20));
    assert_eq!(tr_deaf, vec![(42, false)]);
    assert!(out.is_empty());
}

#[test]
fn pipeline_applies_audio_settings_bandwidth_and_target_clamping() {
    let pipeline = LiveVoicePipeline::new(VoicePipelineConfig::default()).expect("pipeline");
    pipeline.update_server_max_bandwidth(Some(72_000));
    assert_eq!(pipeline.effective_bitrate_bps(), 40_000);

    let settings = AudioSettings {
        opus_frame_ms: 10,
        opus_bitrate_bps: 64_000,
        opus_vbr: false,
        ..AudioSettings::default()
    };
    pipeline.apply_audio_settings(&settings).expect("apply");
    // 10 ms overhead is 57_600 -> 72_000 - 57_600 = 14_400
    assert_eq!(pipeline.effective_bitrate_bps(), 14_400);

    let (tap_tx, mut tap_rx) = mpsc::unbounded_channel();
    pipeline.set_outgoing_tap(Some(tap_tx));
    pipeline.set_active_target(255);
    assert_eq!(pipeline.active_target(), VOICE_TARGET_MAX);

    let pcm10 = tone_pcm(SAMPLES_PER_10MS);
    pipeline.push_capture_pcm(&pcm10, true).expect("tx 10ms");
    let pkt = tap_rx.try_recv().expect("pkt");
    assert_eq!(pkt.frames, 1);
    assert_eq!(pkt.target, VOICE_TARGET_MAX);
}
