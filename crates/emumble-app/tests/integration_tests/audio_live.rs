mod bridge_pcm;
mod lifecycle_race;
mod mock_mumble_tls;
mod preview_tone;
mod ptt_controller;
mod self_deafen;

use std::sync::{Arc, Mutex};

use emumble_app::bridge::{BridgeConfig, LiveBackendHandler, UiBridge};
use emumble_app::services::{LiveServices, NoopShortcutHost, init_tls_provider};
use emumble_app::state::{self, AppState};
use emumble_audio::{AudioEngineState, MockAudioHal};
use emumble_core::config::TransmissionMode;
use emumble_core::{
    AppEvent, AudioSettingsUpdateDto, BackendCommand, ConfigStore, NoticeLevel, ServerId, UserKey,
    UserOverrideKey,
};
use emumble_mumble::LiveMumbleConfig;

use crate::helpers::{CountingWaker, TEST_WAIT_TIMEOUT, TempDirGuard, isolated_paths, wait_until};

#[test]
fn ui_bridge_audio_commands_roundtrip_persistence_and_preview() {
    let _ = init_tls_provider();
    let temp = TempDirGuard::new("emumble-audio-roundtrip");
    let paths = isolated_paths(temp.path());
    let store = Arc::new(Mutex::new(
        ConfigStore::open(paths.clone()).expect("open store"),
    ));
    let waker = Arc::new(CountingWaker::default());
    let hal = Arc::new(MockAudioHal::new());

    let services = LiveServices::from_config_store_with_audio(
        Arc::clone(&store),
        waker.clone(),
        LiveMumbleConfig::default(),
        Some(hal.clone()),
        Arc::new(NoopShortcutHost),
    )
    .expect("build LiveServices");

    // Hardware must not open eagerly on construction.
    assert_eq!(services.audio.engine_state(), AudioEngineState::Stopped);
    assert_eq!(hal.open_count(emumble_audio::AudioDirection::Input), 0);
    assert_eq!(hal.open_count(emumble_audio::AudioDirection::Output), 0);

    let mut bridge = UiBridge::start_with_handler(
        waker,
        BridgeConfig::default(),
        LiveBackendHandler::with_services(services.clone()),
    )
    .expect("start bridge");
    let handle = bridge.handle();
    let mut ui = AppState::default();

    handle
        .send_command(BackendCommand::RefreshAudioDevices)
        .expect("refresh devices");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        !ui.audio_inputs.is_empty() && !ui.audio_outputs.is_empty()
    }));

    hal.set_mic_tone(440.0, 0.3);
    handle
        .send_command(BackendCommand::StartAudioPreview)
        .expect("start preview");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.audio_health
            .as_ref()
            .is_some_and(|h| h.running && !h.degraded && h.capture_active && h.playback_active)
    }));

    handle
        .send_command(BackendCommand::SetPttActive(true))
        .expect("ptt on");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.audio_meter.transmitting && ui.audio_meter.ptt_active && ui.audio_meter.input_rms_bp > 0
    }));

    let dto = AudioSettingsUpdateDto {
        transmission_mode: TransmissionMode::Vad,
        vad_threshold_centi_db: -4500,
        vad_attack_ms: 30,
        vad_hold_ms: 300,
        aec_enabled: false,
        master_output_gain_millis: 1400,
        opus_frame_ms: 10,
        ..AudioSettingsUpdateDto::default()
    };
    handle
        .send_command(BackendCommand::ApplyAudioSettings(dto))
        .expect("apply settings");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.audio_mixer
            .as_ref()
            .is_some_and(|m| m.master_gain_millis == 1400)
    }));

    handle
        .send_command(BackendCommand::SetMasterOutputGainMillis(850))
        .expect("set master gain");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.audio_mixer
            .as_ref()
            .is_some_and(|m| m.master_gain_millis == 850)
    }));

    let _ = state::render(&ui);

    handle
        .send_command(BackendCommand::StopAudioPreview)
        .expect("stop preview");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.audio_health
            .as_ref()
            .is_some_and(|h| !h.running && !h.capture_active && !h.playback_active)
    }));

    bridge.shutdown();

    let reopened = ConfigStore::open(paths).expect("reopen store");
    let saved = reopened.audio_settings();
    assert_eq!(saved.transmission_mode, TransmissionMode::Vad);
    assert_eq!(saved.vad_attack_ms, 30);
    assert!(!saved.aec_enabled);
    assert_eq!(saved.opus_frame_ms, 10);
    assert!((saved.master_output_gain - 0.85).abs() < 0.001);
}

#[test]
fn ui_bridge_self_mute_deaf_and_user_override_persistence() {
    let _ = init_tls_provider();
    let temp = TempDirGuard::new("emumble-audio-overrides");
    let paths = isolated_paths(temp.path());
    let store = Arc::new(Mutex::new(
        ConfigStore::open(paths.clone()).expect("open store"),
    ));
    let waker = Arc::new(CountingWaker::default());
    let services = LiveServices::from_config_store_with_audio(
        Arc::clone(&store),
        waker.clone(),
        LiveMumbleConfig::default(),
        Some(Arc::new(MockAudioHal::new())),
        Arc::new(NoopShortcutHost),
    )
    .expect("build LiveServices");

    let mut bridge = UiBridge::start_with_handler(
        waker,
        BridgeConfig::default(),
        LiveBackendHandler::with_services(services.clone()),
    )
    .expect("start bridge");
    let handle = bridge.handle();
    let mut ui = AppState::default();

    handle
        .send_command(BackendCommand::SetSelfMute(true))
        .expect("self mute");
    handle
        .send_command(BackendCommand::SetSelfDeaf(true))
        .expect("self deaf");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        let snap = services.audio.mixer_snapshot();
        snap.self_muted
            && snap.self_deafened
            && services.mumble.voice_pipeline().self_mute()
            && services.mumble.voice_pipeline().self_deaf()
    }));
    assert!(
        !ui.notifications
            .iter()
            .any(|(lvl, _)| *lvl == NoticeLevel::Error),
        "offline self mute/deaf must not emit spurious error notices: {:?}",
        ui.notifications
    );

    // Without active bookmark: session-only override, nothing written to ConfigStore.
    let bob = UserKey::name("bob").expect("bob key");
    handle
        .send_command(BackendCommand::SetParticipantGainMillis {
            user: bob.clone(),
            gain_millis: 1250,
        })
        .expect("session gain");
    handle
        .send_command(BackendCommand::SetParticipantMuted {
            user: bob.clone(),
            muted: true,
        })
        .expect("session mute");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.audio_mixer.as_ref().is_some_and(|m| {
            m.speakers
                .iter()
                .any(|s| s.user == bob && s.gain_millis == 1250 && s.muted)
        })
    }));
    assert!(store.lock().unwrap().user_overrides().is_empty());

    // With active bookmark: overrides persist to user_overrides.toml.
    let srv_id = ServerId::parse("srv-main").expect("server id");
    services
        .audio_bridge
        .set_active_bookmark_id(Some(srv_id.clone()));
    let alice = UserKey::cert_hash("aabbccdd").expect("alice key");
    handle
        .send_command(BackendCommand::SetParticipantGainMillis {
            user: alice.clone(),
            gain_millis: 1600,
        })
        .expect("bookmark gain");
    handle
        .send_command(BackendCommand::SetParticipantMuted {
            user: alice.clone(),
            muted: true,
        })
        .expect("bookmark mute");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        let reopened = ConfigStore::open(paths.clone()).expect("reopen");
        let (vol, muted) =
            reopened.effective_user_override(&UserOverrideKey::new(srv_id.clone(), alice.clone()));
        (vol - 1.6).abs() < 0.001 && muted
    }));

    bridge.shutdown();
}

#[test]
fn headless_missing_hardware_preview_degrades_gracefully() {
    let _ = init_tls_provider();
    let waker = Arc::new(CountingWaker::default());
    let services = LiveServices::in_memory_with_audio(
        waker.clone(),
        LiveMumbleConfig::default(),
        Some(Arc::new(MockAudioHal::empty())),
        Arc::new(NoopShortcutHost),
    )
    .expect("in-memory LiveServices");
    assert_eq!(services.audio.engine_state(), AudioEngineState::Stopped);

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
        .expect("start preview with empty hal");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.audio_health
            .as_ref()
            .is_some_and(|h| h.degraded && h.last_error.is_some())
            && ui
                .notifications
                .iter()
                .any(|(lvl, msg)| *lvl == NoticeLevel::Warning && msg.contains("unavailable"))
    }));
    let _ = state::render(&ui);

    // Ensure audio_events applied via AppState stay idempotent when repeated.
    let health = ui.audio_health.clone().expect("health");
    assert!(!ui.apply_event(AppEvent::AudioHealthUpdated(health)));

    bridge.shutdown();
}
