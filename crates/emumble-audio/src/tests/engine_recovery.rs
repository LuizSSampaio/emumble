//! Unit & integration tests for `LiveAudioEngine`, `MockAudioHal`, resampling, AEC3, and recovery.

mod fixtures;
mod hotplug;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;

use emumble_core::ids::UserKey;

use self::fixtures::{
    RecordingTelemetry, SineAuxTrack, TestCaptureSink, TonePlaybackSource, wait_until,
};
use crate::{
    AudioDeviceInfo, AudioDirection, AudioDspParams, AudioEngine, AudioEngineState,
    AudioStreamConfig, AudioTransmissionMode, INTERNAL_FRAME_SAMPLES_MONO, LiveAudioEngine,
    MockAudioHal, compute_rms_peak,
};

#[test]
fn full_duplex_44k1_and_96k_4ch_resampling_and_telemetry() {
    let hal = Arc::new(MockAudioHal::empty());
    hal.add_device(AudioDeviceInfo {
        id: "mic-44k".to_owned(),
        name: "USB Mic 44.1k".to_owned(),
        direction: AudioDirection::Input,
        is_default: true,
        sample_rate_hz: 44_100,
        channels: 2,
    });
    hal.add_device(AudioDeviceInfo {
        id: "spk-96k-4ch".to_owned(),
        name: "Surround 96k".to_owned(),
        direction: AudioDirection::Output,
        is_default: true,
        sample_rate_hz: 96_000,
        channels: 4,
    });
    hal.set_mic_tone(440.0, 0.35);

    let sink = Arc::new(TestCaptureSink::new());
    let source = Arc::new(TonePlaybackSource::new("alice", 520.0, 0.25));
    let telemetry = Arc::new(RecordingTelemetry::default());
    let aux = Arc::new(SineAuxTrack::new("vdo-share"));

    let engine = LiveAudioEngine::with_hal(hal.clone())
        .with_capture_sink(sink.clone())
        .with_playback_source(source)
        .with_telemetry_listener(telemetry.clone())
        .with_auxiliary_track(aux);

    assert_eq!(engine.list_devices(AudioDirection::Input).unwrap().len(), 1);
    assert_eq!(
        engine.list_devices(AudioDirection::Output).unwrap().len(),
        1
    );

    engine
        .configure_dsp(AudioDspParams {
            aec_enabled: false,
            noise_suppression_enabled: false,
            agc_enabled: false,
            transmission_mode: AudioTransmissionMode::PushToTalk,
            ..Default::default()
        })
        .unwrap();
    engine.set_master_gain(1.0).unwrap();
    engine
        .set_participant_gain(&UserKey::name("alice").unwrap(), 1.2)
        .unwrap();
    engine.set_ptt_active(true).unwrap();

    engine
        .start_playback(AudioStreamConfig::default_playback())
        .unwrap();
    engine
        .start_capture(AudioStreamConfig::default_capture())
        .unwrap();
    assert_eq!(engine.engine_state(), AudioEngineState::Running);

    assert!(wait_until(Duration::from_millis(800), || {
        hal.speaker_output_len() >= 960 * 4 * 4
            && telemetry.meter_count.load(Ordering::Relaxed) >= 2
    }));

    let captured = sink.take();
    assert!(!captured.is_empty());
    assert!(
        captured
            .iter()
            .all(|(pcm, _)| pcm.len() == INTERNAL_FRAME_SAMPLES_MONO)
    );
    assert!(captured.iter().any(|(pcm, tx)| {
        let (rms, _) = compute_rms_peak(pcm);
        *tx && rms > 0.05
    }));

    let spk = hal.take_speaker_output();
    let (spk_rms, _) = compute_rms_peak(&spk);
    assert!(spk_rms > 0.01);
    assert!(telemetry.mixer_count.load(Ordering::Relaxed) >= 1);

    assert!(engine.remove_auxiliary_track("vdo-share"));
    engine.clear_participant_overrides();
    engine.stop_capture().unwrap();
    engine.stop_playback().unwrap();
    assert_eq!(engine.engine_state(), AudioEngineState::Stopped);
}

#[test]
fn playback_only_timer_pacing_and_aec3_echo_suppression() {
    let hal = Arc::new(MockAudioHal::new());
    let source = Arc::new(TonePlaybackSource::new("bob", 300.0, 0.35));
    let engine = LiveAudioEngine::with_hal(hal.clone()).with_playback_source(source.clone());

    engine
        .start_playback(AudioStreamConfig::default_playback())
        .unwrap();
    assert!(wait_until(Duration::from_millis(400), || {
        hal.speaker_output_len() >= 960 * 5
    }));
    let pb_only = hal.take_speaker_output();
    assert!(compute_rms_peak(&pb_only).0 > 0.05);
    engine.stop_playback().unwrap();

    // Full-duplex AEC3 ERLE with simulated acoustic echo coupling.
    hal.set_echo_coupling(240, 0.6);
    let sink = Arc::new(TestCaptureSink::new());
    let aec_engine = LiveAudioEngine::with_hal(hal.clone())
        .with_playback_source(source)
        .with_capture_sink(sink.clone());

    aec_engine
        .configure_dsp(AudioDspParams {
            aec_enabled: false,
            noise_suppression_enabled: false,
            agc_enabled: false,
            transmission_mode: AudioTransmissionMode::Continuous,
            ..Default::default()
        })
        .unwrap();
    aec_engine
        .start_playback(AudioStreamConfig::default_playback())
        .unwrap();
    aec_engine
        .start_capture(AudioStreamConfig::default_capture())
        .unwrap();

    thread::sleep(Duration::from_millis(250));
    let no_aec_frames = sink.take();
    let no_aec_rms: f32 = no_aec_frames
        .iter()
        .rev()
        .take(5)
        .map(|(f, _)| compute_rms_peak(f).0)
        .sum::<f32>()
        / 5.0_f32.max(1.0);

    aec_engine
        .configure_dsp(AudioDspParams {
            aec_enabled: true,
            noise_suppression_enabled: false,
            agc_enabled: false,
            transmission_mode: AudioTransmissionMode::Continuous,
            ..Default::default()
        })
        .unwrap();
    thread::sleep(Duration::from_millis(600));
    let _ = sink.take();
    thread::sleep(Duration::from_millis(300));
    let with_aec_frames = sink.take();
    let with_aec_rms: f32 = with_aec_frames
        .iter()
        .rev()
        .take(5)
        .map(|(f, _)| compute_rms_peak(f).0)
        .sum::<f32>()
        / 5.0_f32.max(1.0);

    assert!(
        no_aec_rms > 0.05 && with_aec_rms < no_aec_rms * 0.5,
        "expected AEC3 to suppress coupled echo: no_aec={no_aec_rms}, with_aec={with_aec_rms}"
    );
}

#[test]
fn non_power_of_two_3ch_and_6ch_devices_preserve_frame_alignment() {
    let hal = Arc::new(MockAudioHal::empty());
    hal.add_device(AudioDeviceInfo {
        id: "mic-3ch".to_owned(),
        name: "3-Channel Array".to_owned(),
        direction: AudioDirection::Input,
        is_default: true,
        sample_rate_hz: 44_100,
        channels: 3,
    });
    hal.add_device(AudioDeviceInfo {
        id: "spk-6ch".to_owned(),
        name: "5.1 Surround".to_owned(),
        direction: AudioDirection::Output,
        is_default: true,
        sample_rate_hz: 48_000,
        channels: 6,
    });
    hal.set_mic_tone(440.0, 0.35);

    let sink = Arc::new(TestCaptureSink::new());
    let source = Arc::new(TonePlaybackSource::new("surround", 520.0, 0.25));
    let engine = LiveAudioEngine::with_hal(hal.clone())
        .with_capture_sink(sink.clone())
        .with_playback_source(source);

    engine
        .configure_dsp(AudioDspParams {
            aec_enabled: false,
            noise_suppression_enabled: false,
            agc_enabled: false,
            transmission_mode: AudioTransmissionMode::Continuous,
            ..Default::default()
        })
        .unwrap();
    engine
        .start_playback(AudioStreamConfig::default_playback())
        .unwrap();
    engine
        .start_capture(AudioStreamConfig::default_capture())
        .unwrap();

    assert!(wait_until(Duration::from_millis(800), || {
        hal.speaker_output_len() >= 480 * 6 * 3
    }));

    let captured = sink.take();
    assert!(!captured.is_empty());
    assert!(
        captured
            .iter()
            .all(|(pcm, tx)| *tx && pcm.len() == INTERNAL_FRAME_SAMPLES_MONO)
    );
    assert!(
        captured
            .iter()
            .any(|(pcm, _)| compute_rms_peak(pcm).0 > 0.05)
    );

    let spk = hal.take_speaker_output();
    assert_eq!(spk.len() % 6, 0);
    assert!(compute_rms_peak(&spk).0 > 0.05);
}

#[test]
fn participant_overrides_present_before_worker_start_survive_initial_snapshot() {
    let hal = Arc::new(MockAudioHal::new());
    let user = UserKey::name("bob").unwrap();
    let engine = LiveAudioEngine::with_hal(hal);

    engine.set_participant_gain(&user, 1.25).unwrap();
    engine.set_participant_muted(&user, true).unwrap();

    engine
        .start_playback(AudioStreamConfig::default_playback())
        .unwrap();

    let snap = engine.mixer_snapshot();
    assert!(
        snap.channels.iter().any(|channel| {
            channel.user == user && (channel.gain - 1.25).abs() < 0.001 && channel.muted
        }),
        "worker startup must apply existing overrides: {:?}",
        snap.channels
    );

    engine.stop_playback().unwrap();
}
