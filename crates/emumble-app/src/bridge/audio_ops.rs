//! Non-blocking audio device enumeration, settings persistence, mixer overrides, and preview ops.

use std::time::Duration;

use emumble_audio::AudioDirection;
use emumble_core::config::{SoundEffect, TransmissionMode};
use emumble_core::{
    AppEvent, AudioSettingsUpdateDto, ConnectionPhase, NoticeLevel, UserKey, UserOverrideKey,
};
use emumble_mumble::MumbleClient;

use crate::services::LiveServices;
use crate::services::audio_init::{apply_settings_to_engine, device_info_to_dto, mixer_to_dto};

use super::waker::EventEmitter;

pub(super) fn spawn_refresh_audio_devices(services: &LiveServices, events: &EventEmitter) {
    let services = services.clone();
    let emitter = events.clone();
    tokio::task::spawn_blocking(move || {
        let mut errors = Vec::new();
        let inputs = match services.audio.list_devices(AudioDirection::Input) {
            Ok(list) => list.into_iter().map(device_info_to_dto).collect(),
            Err(err) => {
                errors.push(format!("input devices: {err}"));
                Vec::new()
            }
        };
        let outputs = match services.audio.list_devices(AudioDirection::Output) {
            Ok(list) => list.into_iter().map(device_info_to_dto).collect(),
            Err(err) => {
                errors.push(format!("output devices: {err}"));
                Vec::new()
            }
        };
        if !errors.is_empty() {
            emitter.emit(AppEvent::Notification {
                level: NoticeLevel::Warning,
                message: format!("Audio device enumeration warning: {}", errors.join("; ")),
            });
        }
        emitter.emit(AppEvent::AudioDevicesUpdated { inputs, outputs });
    });
}

pub(super) fn handle_apply_audio_settings(
    services: &LiveServices,
    dto: AudioSettingsUpdateDto,
    events: &EventEmitter,
) {
    let settings = match dto.to_audio_settings() {
        Ok(valid) => valid,
        Err(err) => {
            events.emit(AppEvent::Notification {
                level: NoticeLevel::Error,
                message: format!("Invalid audio settings: {err}"),
            });
            return;
        }
    };

    let prev = services.current_audio_settings();
    if let Err(err) = apply_settings_to_engine(&*services.audio, &settings) {
        events.emit(AppEvent::Notification {
            level: NoticeLevel::Error,
            message: err.to_string(),
        });
        return;
    }

    services
        .audio_bridge
        .set_opus_frame_ms(settings.opus_frame_ms);
    if let Err(err) = services.mumble.apply_audio_settings(&settings) {
        events.emit(AppEvent::Notification {
            level: NoticeLevel::Error,
            message: err.to_string(),
        });
        return;
    }

    services.set_current_audio_settings(settings.clone());

    let ptt_target = (settings.transmission_mode == TransmissionMode::PushToTalk)
        .then(|| settings.ptt_shortcut.clone())
        .flatten();
    services.ptt.set_shortcut(ptt_target);

    if let Some(store) = &services.config_store {
        let mut guard = store.lock().unwrap_or_else(|e| e.into_inner());
        if let Err(err) = guard
            .set_audio_settings(settings.clone())
            .and_then(|()| guard.save_config())
        {
            events.emit(AppEvent::Notification {
                level: NoticeLevel::Error,
                message: format!("Failed to save audio settings: {err}"),
            });
        }
    }

    let streams_active =
        services.is_preview_active() || services.mumble.phase() == ConnectionPhase::Connected;
    let devices_changed = prev.input_device_id != settings.input_device_id
        || prev.output_device_id != settings.output_device_id;
    if streams_active && devices_changed {
        spawn_sync_audio_streams(services, events);
    }
    events.emit(AppEvent::AudioMixerUpdated(mixer_to_dto(
        services.audio.mixer_snapshot(),
    )));
}

pub(super) fn handle_set_master_output_gain(
    services: &LiveServices,
    gain_millis: u16,
    events: &EventEmitter,
) {
    let gain = f32::from(gain_millis) / 1_000.0;
    if let Err(err) = services.audio.set_master_gain(gain) {
        events.emit(AppEvent::Notification {
            level: NoticeLevel::Error,
            message: err.to_string(),
        });
        return;
    }

    let mut current = services.current_audio_settings();
    current.master_output_gain = gain;
    services.set_current_audio_settings(current);

    if let Some(store) = &services.config_store {
        let mut guard = store.lock().unwrap_or_else(|e| e.into_inner());
        let mut persisted = guard.audio_settings().clone();
        persisted.master_output_gain = gain;
        if let Err(err) = guard
            .set_audio_settings(persisted)
            .and_then(|()| guard.save_config())
        {
            events.emit(AppEvent::Notification {
                level: NoticeLevel::Error,
                message: format!("Failed to save master output gain: {err}"),
            });
        }
    }

    events.emit(AppEvent::AudioMixerUpdated(mixer_to_dto(
        services.audio.mixer_snapshot(),
    )));
}

pub(super) fn handle_set_participant_gain(
    services: &LiveServices,
    user: UserKey,
    gain_millis: u16,
    events: &EventEmitter,
) {
    let gain = f32::from(gain_millis) / 1_000.0;
    if let Err(err) = services.audio.set_participant_gain(&user, gain) {
        events.emit(AppEvent::Notification {
            level: NoticeLevel::Error,
            message: err.to_string(),
        });
        return;
    }

    save_participant_override(services, &user, Some(gain), None, events, "gain");

    events.emit(AppEvent::AudioMixerUpdated(mixer_to_dto(
        services.audio.mixer_snapshot(),
    )));
}

pub(super) fn handle_set_participant_muted(
    services: &LiveServices,
    user: UserKey,
    muted: bool,
    events: &EventEmitter,
) {
    if let Err(err) = services.audio.set_participant_muted(&user, muted) {
        events.emit(AppEvent::Notification {
            level: NoticeLevel::Error,
            message: err.to_string(),
        });
        return;
    }

    save_participant_override(services, &user, None, Some(muted), events, "mute");

    events.emit(AppEvent::AudioMixerUpdated(mixer_to_dto(
        services.audio.mixer_snapshot(),
    )));
}

fn save_participant_override(
    services: &LiveServices,
    user: &UserKey,
    gain: Option<f32>,
    muted: Option<bool>,
    events: &EventEmitter,
    field_label: &str,
) {
    let (Some(server_id), Some(store)) = (
        services.audio_bridge.active_bookmark_id(),
        services.config_store.as_ref(),
    ) else {
        return;
    };
    let key = UserOverrideKey::new(server_id, user.clone());
    let mut guard = store.lock().unwrap_or_else(|e| e.into_inner());
    let (current_gain, current_muted) = guard.effective_user_override(&key);
    let gain = gain.unwrap_or(current_gain);
    let muted = muted.unwrap_or(current_muted);
    let result = guard
        .set_user_override_values(key, gain, muted)
        .and_then(|()| guard.save_user_overrides());
    drop(guard);
    match result {
        Ok(()) => services
            .audio_bridge
            .record_applied_override(user, gain, muted),
        Err(err) => {
            events.emit(AppEvent::Notification {
                level: NoticeLevel::Error,
                message: format!("Failed to save user {field_label} override: {err}"),
            });
        }
    }
}

pub(super) fn handle_set_ptt_active(services: &LiveServices, active: bool, events: &EventEmitter) {
    if let Err(err) = services.audio.set_ptt_active(active) {
        events.emit(AppEvent::Notification {
            level: NoticeLevel::Error,
            message: err.to_string(),
        });
    }
}

pub(super) fn spawn_start_audio_preview(services: &LiveServices, events: &EventEmitter) {
    services.set_preview_active(true);
    spawn_sync_audio_streams(services, events);
}

pub(super) fn spawn_stop_audio_preview(services: &LiveServices, events: &EventEmitter) {
    services.set_preview_active(false);
    spawn_sync_audio_streams(services, events);
}

pub(super) fn spawn_sound_effect(
    services: &LiveServices,
    effect: SoundEffect,
    events: &EventEmitter,
) {
    if !services.sound_effects.play(effect) {
        return;
    }
    let needs_stream =
        !services.is_preview_active() && services.mumble.phase() != ConnectionPhase::Connected;
    if !needs_stream {
        return;
    }
    spawn_sync_audio_streams(services, events);
    let services = services.clone();
    let emitter = events.clone();
    tokio::spawn(async move {
        while services.sound_effects.is_playing() {
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
        if !services.is_preview_active() && services.mumble.phase() == ConnectionPhase::Disconnected
        {
            spawn_sync_audio_streams(&services, &emitter);
        }
    });
}

pub(super) fn spawn_sync_audio_streams(services: &LiveServices, events: &EventEmitter) {
    let services = services.clone();
    let emitter = events.clone();
    tokio::task::spawn_blocking(move || {
        let (health, warning) = services.sync_audio_streams();
        let health_ev = AppEvent::AudioHealthUpdated(health);
        if !services.push_event(health_ev.clone()) {
            emitter.emit(health_ev);
        }
        if let Some(message) = warning {
            let notice_ev = AppEvent::Notification {
                level: NoticeLevel::Warning,
                message,
            };
            if !services.push_event(notice_ev.clone()) {
                emitter.emit(notice_ev);
            }
        }
    });
}
