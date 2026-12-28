//! Integration coverage for the local audio preview test tone.

use std::sync::Arc;

use emumble_app::bridge::{BridgeConfig, LiveBackendHandler, UiBridge};
use emumble_app::services::{LiveServices, NoopShortcutHost, init_tls_provider};
use emumble_app::state::AppState;
use emumble_audio::{AudioDeviceInfo, AudioDirection, MockAudioHal};
use emumble_core::BackendCommand;
use emumble_core::config::AudioSettings;
use emumble_mumble::LiveMumbleConfig;

use crate::helpers::{CountingWaker, TEST_WAIT_TIMEOUT, wait_until};

const ALT_OUTPUT_ID: &str = "mock-output-alt-44k";

fn assert_audible_tone(samples: &[f32]) {
    assert!(!samples.is_empty(), "preview produced no speaker samples");
    let peak = samples
        .iter()
        .fold(0.0_f32, |max, sample| max.max(sample.abs()));
    assert!(peak > 0.05, "preview tone must be audible, peak {peak}");
    assert!(
        samples
            .iter()
            .all(|sample| sample.is_finite() && sample.abs() <= 1.0),
        "preview tone must contain finite, unclipped samples"
    );
}

#[test]
fn audio_preview_emits_test_tone_on_selected_output_device() {
    let _ = init_tls_provider();
    let hal = Arc::new(MockAudioHal::new());
    hal.add_device(AudioDeviceInfo {
        id: ALT_OUTPUT_ID.to_owned(),
        name: "USB Headphones".to_owned(),
        direction: AudioDirection::Output,
        is_default: false,
        sample_rate_hz: 44_100,
        channels: 2,
    });
    let config = LiveMumbleConfig {
        audio_settings: AudioSettings {
            output_device_id: Some(ALT_OUTPUT_ID.to_owned()),
            ..AudioSettings::default()
        },
        ..LiveMumbleConfig::default()
    };
    let waker = Arc::new(CountingWaker::default());
    let services = LiveServices::in_memory_with_audio(
        waker.clone(),
        config,
        Some(hal.clone()),
        Arc::new(NoopShortcutHost),
    )
    .expect("build LiveServices");
    let mut bridge = UiBridge::start_with_handler(
        waker,
        BridgeConfig::default(),
        LiveBackendHandler::with_services(services),
    )
    .expect("start bridge");
    let handle = bridge.handle();
    let mut ui = AppState::default();

    assert_eq!(hal.speaker_output_len(), 0);
    handle
        .send_command(BackendCommand::StartAudioPreview)
        .expect("start preview");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.audio_health
            .as_ref()
            .is_some_and(|health| health.running && health.capture_active && health.playback_active)
    }));
    assert_eq!(
        hal.active_stream_device_id(AudioDirection::Output)
            .as_deref(),
        Some(ALT_OUTPUT_ID)
    );
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        hal.speaker_output_len() >= 4_410
    }));
    assert_audible_tone(&hal.take_speaker_output());

    handle
        .send_command(BackendCommand::StopAudioPreview)
        .expect("stop preview");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.audio_health.as_ref().is_some_and(|health| {
            !health.running && !health.capture_active && !health.playback_active
        })
    }));
    let _ = hal.take_speaker_output();
    std::thread::sleep(std::time::Duration::from_millis(30));
    assert_eq!(
        hal.speaker_output_len(),
        0,
        "preview tone must stop when preview is stopped"
    );
    bridge.shutdown();
}

#[test]
fn audio_preview_tone_plays_when_input_device_is_unavailable() {
    let _ = init_tls_provider();
    let hal = Arc::new(MockAudioHal::empty());
    hal.add_device(AudioDeviceInfo {
        id: ALT_OUTPUT_ID.to_owned(),
        name: "USB Headphones".to_owned(),
        direction: AudioDirection::Output,
        is_default: true,
        sample_rate_hz: 44_100,
        channels: 2,
    });
    let config = LiveMumbleConfig {
        audio_settings: AudioSettings {
            output_device_id: Some(ALT_OUTPUT_ID.to_owned()),
            ..AudioSettings::default()
        },
        ..LiveMumbleConfig::default()
    };
    let waker = Arc::new(CountingWaker::default());
    let services = LiveServices::in_memory_with_audio(
        waker.clone(),
        config,
        Some(hal.clone()),
        Arc::new(NoopShortcutHost),
    )
    .expect("build LiveServices");
    let mut bridge = UiBridge::start_with_handler(
        waker,
        BridgeConfig::default(),
        LiveBackendHandler::with_services(services),
    )
    .expect("start bridge");
    let handle = bridge.handle();
    let mut ui = AppState::default();

    handle
        .send_command(BackendCommand::StartAudioPreview)
        .expect("start preview");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.audio_health.as_ref().is_some_and(|health| {
            health.degraded && !health.capture_active && health.playback_active
        })
    }));
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        hal.speaker_output_len() >= 4_410
    }));
    assert_audible_tone(&hal.take_speaker_output());
    bridge.shutdown();
}
