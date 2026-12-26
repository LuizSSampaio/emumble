//! Black-box acceptance tests for VAD, PTT, Continuous mode, and hot-plug recovery (Issues #6 & #7).

use std::sync::Arc;
use std::time::Duration;

use emumble_audio::{
    AudioDeviceInfo, AudioDirection, AudioDspParams, AudioEngine, AudioEngineState,
    AudioStreamConfig, AudioTransmissionMode, INTERNAL_FRAME_SAMPLES_MONO, LiveAudioEngine,
    MockAudioHal, PttGate, TransmissionGate, VadGate,
};

use crate::helpers::{TelemetryRecorder, wait_until};

#[test]
fn vad_gate_rejects_short_transients_and_holds_tail_after_speech() {
    // -30 dBFS threshold, 30 ms attack (3 frames), 40 ms hold (4 frames).
    let mut vad = VadGate::new(-30.0, 30, 40).unwrap();
    let loud = vec![0.25_f32; INTERNAL_FRAME_SAMPLES_MONO];
    let quiet = vec![1e-4_f32; INTERNAL_FRAME_SAMPLES_MONO];

    // Two loud frames (< 30 ms) must not open the gate.
    assert!(!vad.process_frame(&loud));
    assert!(!vad.process_frame(&loud));
    assert!(vad.attack_progress() > 0.5 && vad.attack_progress() < 1.0);

    // A quiet frame resets the attack counter.
    assert!(!vad.process_frame(&quiet));
    assert_eq!(vad.attack_progress(), 0.0);

    // Three consecutive loud frames open the gate.
    assert!(!vad.process_frame(&loud));
    assert!(!vad.process_frame(&loud));
    assert!(vad.process_frame(&loud));
    assert!(vad.is_open());

    // Dropping below threshold holds open for 4 frames (40 ms), then closes on the 5th.
    for _ in 0..4 {
        assert!(vad.process_frame(&quiet));
    }
    assert!(!vad.process_frame(&quiet));
    assert!(!vad.is_open());
}

#[test]
fn ptt_gate_opens_immediately_is_idempotent_and_holds_exact_release_tail() {
    let mut ptt = PttGate::new(50).unwrap(); // 5 x 10 ms tail frames
    assert!(!ptt.is_transmitting());

    // Repeated press (auto-repeat) remains open without disrupting tail.
    assert!(ptt.step_10ms(true));
    assert!(ptt.step_10ms(true));
    assert!(ptt.is_key_held());

    // Release starts exact 5-frame (50 ms) release tail.
    for remaining in (0..5).rev() {
        assert!(ptt.step_10ms(false));
        assert_eq!(ptt.tail_remaining_frames(), remaining);
    }
    assert!(!ptt.step_10ms(false));
    assert!(!ptt.is_transmitting());

    // Zero-ms release delay closes immediately on release.
    ptt.set_release_delay_ms(0).unwrap();
    assert!(ptt.step_10ms(true));
    assert!(!ptt.step_10ms(false));
}

#[test]
fn transmission_gate_supports_continuous_mode_and_respects_mute_and_deafen() {
    let mut gate = TransmissionGate::default();
    gate.apply_params(&AudioDspParams {
        transmission_mode: AudioTransmissionMode::Continuous,
        vad_threshold_db: -20.0,
        vad_attack_ms: 20,
        vad_hold_ms: 100,
        ptt_release_delay_ms: 0,
        ..Default::default()
    })
    .unwrap();

    let silence = vec![0.0_f32; INTERNAL_FRAME_SAMPLES_MONO];
    let st_open = gate.evaluate_10ms(&silence);
    assert!(st_open.transmitting);

    gate.self_muted = true;
    assert!(!gate.evaluate_10ms(&silence).transmitting);

    gate.self_muted = false;
    gate.self_deafened = true;
    assert!(!gate.evaluate_10ms(&silence).transmitting);
}

#[test]
fn hotplug_default_device_change_recovers_running_degraded_running() {
    let hal = Arc::new(MockAudioHal::new());
    hal.add_device(AudioDeviceInfo {
        id: "usb-mic-new".to_owned(),
        name: "USB Headset Mic".to_owned(),
        direction: AudioDirection::Input,
        is_default: false,
        sample_rate_hz: 48_000,
        channels: 1,
    });
    let telemetry = Arc::new(TelemetryRecorder::default());
    let engine = LiveAudioEngine::with_hal(hal.clone()).with_telemetry_listener(telemetry.clone());

    engine
        .start_capture(AudioStreamConfig::default_capture())
        .unwrap();
    assert_eq!(engine.engine_state(), AudioEngineState::Running);
    assert_eq!(
        hal.active_stream_device_id(AudioDirection::Input)
            .as_deref(),
        Some("mock-input-default")
    );

    // Switch system default and trigger DeviceChanged with transient open failure.
    hal.set_default_device(AudioDirection::Input, "usb-mic-new")
        .unwrap();
    hal.set_fail_next_open(AudioDirection::Input, 1);
    assert!(hal.trigger_stream_error(AudioDirection::Input, "DeviceChanged"));

    assert!(wait_until(Duration::from_millis(600), || {
        engine.engine_state() == AudioEngineState::Degraded
    }));
    assert!(wait_until(Duration::from_millis(1_200), || {
        engine.engine_state() == AudioEngineState::Running
    }));
    assert_eq!(
        hal.active_stream_device_id(AudioDirection::Input)
            .as_deref(),
        Some("usb-mic-new")
    );

    engine.stop_capture().unwrap();
    let health_log = telemetry.health.lock().expect("health");
    assert!(health_log.iter().any(|h| h.degraded));
    assert!(health_log.iter().any(|h| !h.degraded && h.running));
}

#[test]
fn pinned_output_disconnect_falls_back_to_system_default_after_grace_window() {
    let hal = Arc::new(MockAudioHal::new());
    hal.add_device(AudioDeviceInfo {
        id: "usb-dac".to_owned(),
        name: "USB DAC".to_owned(),
        direction: AudioDirection::Output,
        is_default: false,
        sample_rate_hz: 48_000,
        channels: 2,
    });

    let engine = LiveAudioEngine::with_hal(hal.clone());
    engine.set_fallback_to_default_on_disconnect(true);

    let mut cfg = AudioStreamConfig::default_playback();
    cfg.device_id = Some("usb-dac".to_owned());
    engine.start_playback(cfg).unwrap();
    assert_eq!(
        hal.active_stream_device_id(AudioDirection::Output)
            .as_deref(),
        Some("usb-dac")
    );

    // Permanently remove pinned DAC and simulate disconnect -> falls back to default after 1s grace.
    assert!(hal.remove_device("usb-dac"));
    assert!(hal.trigger_stream_error(AudioDirection::Output, "AUDCLNT_E_DEVICE_INVALIDATED"));

    assert!(wait_until(Duration::from_millis(500), || {
        engine.engine_state() == AudioEngineState::Degraded
    }));
    assert!(wait_until(Duration::from_millis(2_800), || {
        engine.engine_state() == AudioEngineState::Running
            && hal
                .active_stream_device_id(AudioDirection::Output)
                .as_deref()
                == Some("mock-output-default")
    }));
    assert!(!engine.health_snapshot().degraded);
    engine.stop_playback().unwrap();
}
