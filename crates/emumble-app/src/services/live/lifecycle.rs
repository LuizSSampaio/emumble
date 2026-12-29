//! Lifecycle generation tracking, PTT startup, and audio stream synchronization for [`LiveServices`].

use std::sync::Arc;
use std::sync::atomic::Ordering;

use emumble_core::config::{AudioSettings, TransmissionMode};
use emumble_core::{AppEvent, AudioEngineHealthDto, ConnectionPhase};
use emumble_mumble::MumbleClient;

use super::super::audio_init::{normalize_audio_health, start_streams_for_settings, stop_streams};
use super::LiveServices;

impl LiveServices {
    pub fn current_audio_settings(&self) -> AudioSettings {
        self.audio_settings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn set_current_audio_settings(&self, settings: AudioSettings) {
        *self
            .audio_settings
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = settings;
    }

    pub fn is_preview_active(&self) -> bool {
        self.preview_active.load(Ordering::Acquire)
    }

    pub fn set_preview_active(&self, active: bool) {
        if active {
            self.live_audio.add_auxiliary_track(Arc::new(
                crate::services::audio_preview::PreviewToneTrack::new(),
            ));
        } else {
            self.live_audio
                .remove_auxiliary_track(crate::services::audio_preview::PREVIEW_TONE_TRACK_ID);
        }
        self.preview_active.store(active, Ordering::Release);
    }

    pub fn next_lifecycle_gen(&self) -> u64 {
        self.lifecycle_gen.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub fn current_lifecycle_gen(&self) -> u64 {
        self.lifecycle_gen.load(Ordering::Acquire)
    }

    pub fn set_pending_connect(&self, pending: bool) {
        self.pending_connect.store(pending, Ordering::Release);
    }

    pub fn has_pending_connect(&self) -> bool {
        self.pending_connect.load(Ordering::Acquire)
    }

    pub fn push_event(&self, event: AppEvent) -> bool {
        self.event_tx.send(event).is_ok()
    }

    pub fn normalize_audio_health(&self, health: &mut AudioEngineHealthDto) {
        let mut open_err = self
            .stream_open_error
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        normalize_audio_health(health, &mut open_err);
    }

    /// Applies the initial configured PTT shortcut if transmission mode is `PushToTalk`.
    pub fn apply_startup_ptt(&self) {
        let settings = self.current_audio_settings();
        if settings.transmission_mode == TransmissionMode::PushToTalk {
            self.ptt.set_shortcut(settings.ptt_shortcut);
        } else {
            self.ptt.set_shortcut(None);
        }
    }

    /// Synchronizes active capture/playback streams with preview/connection state.
    pub fn sync_audio_streams(&self) -> (AudioEngineHealthDto, Option<String>) {
        let _guard = self
            .stream_sync_lock
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if self.is_preview_active()
            || self.sound_effects.is_playing()
            || self.mumble.phase() == ConnectionPhase::Connected
        {
            let settings = self.current_audio_settings();
            start_streams_for_settings(&self.live_audio, &settings, &self.stream_open_error)
        } else {
            (
                stop_streams(&self.live_audio, &self.stream_open_error),
                None,
            )
        }
    }

    /// Starts capture and playback streams using the active [`AudioSettings`].
    pub fn start_audio_streams(&self) -> (AudioEngineHealthDto, Option<String>) {
        let _guard = self
            .stream_sync_lock
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let settings = self.current_audio_settings();
        start_streams_for_settings(&self.live_audio, &settings, &self.stream_open_error)
    }

    /// Stops active capture and playback streams.
    pub fn stop_audio_streams(&self) -> AudioEngineHealthDto {
        let _guard = self
            .stream_sync_lock
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        stop_streams(&self.live_audio, &self.stream_open_error)
    }
}
