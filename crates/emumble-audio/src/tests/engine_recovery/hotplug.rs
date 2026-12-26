//! Hot-plug, disconnect backoff recovery, fallback-to-default, and clean Drop tests.

use std::sync::Arc;
use std::time::{Duration, Instant};

use emumble_core::ids::UserKey;

use super::{RecordingTelemetry, wait_until};
use crate::{
    AudioDeviceInfo, AudioDirection, AudioEngine, AudioEngineState, AudioStreamConfig,
    LiveAudioEngine, MockAudioHal,
};

#[test]
fn default_stream_device_changed_recovers_to_new_default() {
    let hal = Arc::new(MockAudioHal::new());
    hal.add_device(AudioDeviceInfo {
        id: "usb-headset-in".to_owned(),
        name: "USB Headset Mic".to_owned(),
        direction: AudioDirection::Input,
        is_default: false,
        sample_rate_hz: 48_000,
        channels: 1,
    });
    let telemetry = Arc::new(RecordingTelemetry::default());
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

    hal.set_default_device(AudioDirection::Input, "usb-headset-in")
        .unwrap();
    hal.set_fail_next_open(AudioDirection::Input, 1);
    assert!(hal.trigger_stream_error(AudioDirection::Input, "DeviceChanged"));

    assert!(wait_until(Duration::from_millis(500), || {
        engine.engine_state() == AudioEngineState::Degraded
    }));
    assert!(wait_until(Duration::from_millis(1_000), || {
        engine.engine_state() == AudioEngineState::Running
    }));
    assert_eq!(
        hal.active_stream_device_id(AudioDirection::Input)
            .as_deref(),
        Some("usb-headset-in")
    );
    assert_eq!(hal.open_count(AudioDirection::Input), 2);

    let events = telemetry.health_events.lock().expect("health");
    assert!(events.iter().any(|h| h.degraded));
    assert!(events.last().is_some_and(|h| !h.degraded && h.running));
}

#[test]
fn pinned_device_recovers_on_replug_or_falls_back_after_grace_window() {
    let hal = Arc::new(MockAudioHal::new());
    let usb_mic = AudioDeviceInfo {
        id: "usb-pinned".to_owned(),
        name: "Pinned USB Mic".to_owned(),
        direction: AudioDirection::Input,
        is_default: false,
        sample_rate_hz: 48_000,
        channels: 1,
    };
    hal.add_device(usb_mic.clone());
    let engine = LiveAudioEngine::with_hal(hal.clone());

    let mut cfg = AudioStreamConfig::default_capture();
    cfg.device_id = Some("usb-pinned".to_owned());
    engine.start_capture(cfg).unwrap();

    // Unplug pinned mic, then replug within 250 ms -> recovers back to pinned device.
    assert!(hal.remove_device("usb-pinned"));
    assert!(hal.trigger_stream_error(AudioDirection::Input, "device unplugged"));
    assert!(wait_until(Duration::from_millis(400), || {
        engine.engine_state() == AudioEngineState::Degraded
    }));

    hal.add_device(usb_mic);
    assert!(wait_until(Duration::from_millis(1_200), || {
        engine.engine_state() == AudioEngineState::Running
    }));
    assert_eq!(
        hal.active_stream_device_id(AudioDirection::Input)
            .as_deref(),
        Some("usb-pinned")
    );

    // Unplug again and leave removed past 1000 ms grace window -> falls back to default.
    assert!(hal.remove_device("usb-pinned"));
    assert!(hal.trigger_stream_error(AudioDirection::Input, "device permanently removed"));
    assert!(wait_until(Duration::from_millis(2_500), || {
        engine.engine_state() == AudioEngineState::Running
            && hal
                .active_stream_device_id(AudioDirection::Input)
                .as_deref()
                == Some("mock-input-default")
    }));
    let health = engine.health_snapshot();
    assert!(!health.degraded);
    assert!(
        health
            .last_error
            .as_deref()
            .is_some_and(|e| e.contains("fell back to system default"))
    );
}

#[test]
fn drop_and_stop_interrupt_degraded_backoff_promptly() {
    let hal = Arc::new(MockAudioHal::new());
    let engine = LiveAudioEngine::with_hal(hal.clone());
    engine
        .start_playback(AudioStreamConfig::default_playback())
        .unwrap();
    hal.set_fail_next_open(AudioDirection::Output, 50);
    assert!(hal.trigger_stream_error(AudioDirection::Output, "output lost"));
    assert!(wait_until(Duration::from_millis(400), || {
        engine.engine_state() == AudioEngineState::Degraded
    }));

    let started = Instant::now();
    drop(engine);
    assert!(
        started.elapsed() < Duration::from_millis(250),
        "Drop should interrupt backoff and join promptly, took {:?}",
        started.elapsed()
    );
}

#[test]
fn engine_implements_all_methods_without_unimplemented() {
    let hal = Arc::new(MockAudioHal::new());
    let engine = LiveAudioEngine::with_hal(hal);
    let user = UserKey::name("charlie").unwrap();

    assert!(engine.list_devices(AudioDirection::Input).is_ok());
    let _ = engine.meter_snapshot();
    engine.set_self_muted(true).unwrap();
    engine.set_self_deafened(true).unwrap();
    assert_eq!(engine.engine_state(), AudioEngineState::Stopped);
    let _ = engine.capture_status();
    let _ = engine.playback_status();
    engine.set_master_gain(1.5).unwrap();
    engine.set_participant_gain(&user, 0.75).unwrap();
    engine.set_participant_muted(&user, true).unwrap();
    let snap = engine.mixer_snapshot();
    assert!(snap.self_muted);
    assert!(snap.self_deafened);
    assert_eq!(snap.master_gain, 1.5);
    assert_eq!(snap.channels.len(), 1);
    assert!(snap.channels[0].muted);
    engine.set_ptt_active(false).unwrap();
    engine.configure_dsp(Default::default()).unwrap();
    engine.stop_capture().unwrap();
    engine.stop_playback().unwrap();
    let _ = engine.backend_info();
}
