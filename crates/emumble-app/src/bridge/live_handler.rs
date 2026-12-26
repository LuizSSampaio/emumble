//! Phase 2/3 live backend command handler delegating asynchronously to [`LiveServices`].

use std::sync::Arc;

use emumble_core::{AppEvent, BackendCommand, ConnectionPhase, NoticeLevel};
use emumble_mumble::MumbleClient;
use tracing::debug;

use crate::services::LiveServices;

use super::audio_ops::{
    handle_apply_audio_settings, handle_set_master_output_gain, handle_set_participant_gain,
    handle_set_participant_muted, handle_set_ptt_active, spawn_refresh_audio_devices,
    spawn_start_audio_preview, spawn_stop_audio_preview, spawn_sync_audio_streams,
};
use super::handler::{BackendHandler, CoordinatorControl};
use super::identity_access::{spawn_export_identity, spawn_unlock_identity};
use super::identity_ops::{spawn_generate_identity, spawn_import_identity};
use super::live_ops::{
    ConnectParams, LifecycleQueue, spawn_connect, spawn_disconnect, spawn_ping_server,
    spawn_session_command, spawn_tofu_decision,
};
use super::waker::EventEmitter;

/// Non-blocking Phase 2/3 [`BackendHandler`] wired to [`LiveServices`].
///
/// Spawns asynchronous protocol, UDP ping, session control, audio, and client identity tasks
/// via `tokio::spawn` / `spawn_blocking` so the coordinator loop and `rune` UI thread never block.
#[derive(Debug)]
pub struct LiveBackendHandler {
    services: LiveServices,
    forwarder_started: bool,
    lifecycle: LifecycleQueue,
}

impl LiveBackendHandler {
    /// Creates a live backend handler backed by `services`.
    pub fn with_services(services: LiveServices) -> Self {
        Self {
            services,
            forwarder_started: false,
            lifecycle: LifecycleQueue::default(),
        }
    }

    /// Returns a reference to the wired [`LiveServices`].
    pub fn services(&self) -> &LiveServices {
        &self.services
    }

    fn ensure_forwarder(&mut self, events: &EventEmitter) {
        if self.forwarder_started {
            return;
        }
        self.forwarder_started = true;
        if let Some(mut rx) = self.services.take_event_rx() {
            let emitter = events.clone();
            let services = self.services.clone();
            tokio::spawn(async move {
                while let Some(mut ev) = rx.recv().await {
                    services.audio_bridge.on_app_event(&ev);
                    match &mut ev {
                        AppEvent::ConnectionStateChanged(ConnectionPhase::Connecting) => {
                            services.set_pending_connect(false);
                        }
                        AppEvent::ConnectionStateChanged(ConnectionPhase::Connected) => {
                            services.set_pending_connect(false);
                            spawn_sync_audio_streams(&services, &emitter);
                        }
                        AppEvent::ConnectionStateChanged(ConnectionPhase::Disconnected) => {
                            if !services.has_pending_connect()
                                && services.mumble.phase() == ConnectionPhase::Disconnected
                            {
                                services.audio_bridge.set_active_bookmark_id(None);
                            }
                            spawn_sync_audio_streams(&services, &emitter);
                        }
                        AppEvent::AudioHealthUpdated(health) => {
                            services.normalize_audio_health(health);
                        }
                        _ => {}
                    }
                    let _ = emitter.emit(ev);
                }
            });
        }
    }
}

impl BackendHandler for LiveBackendHandler {
    fn handle_command(&mut self, cmd: BackendCommand, events: &EventEmitter) -> CoordinatorControl {
        debug!(command = ?cmd, "live backend received command");
        self.ensure_forwarder(events);

        match cmd {
            BackendCommand::Connect {
                bookmark_id,
                endpoint,
                username,
                password,
                identity_id,
            } => {
                spawn_connect(
                    &self.services,
                    &mut self.lifecycle,
                    ConnectParams {
                        bookmark_id,
                        endpoint,
                        username,
                        password,
                        identity_id,
                    },
                    events,
                );
                CoordinatorControl::Continue
            }
            BackendCommand::Disconnect => {
                spawn_disconnect(&self.services, &mut self.lifecycle, events);
                CoordinatorControl::Continue
            }
            BackendCommand::TofuDecision {
                endpoint,
                sha256_hex,
                remember,
                accept,
            } => {
                spawn_tofu_decision(
                    &self.services,
                    &mut self.lifecycle,
                    endpoint,
                    sha256_hex,
                    remember,
                    accept,
                    events,
                );
                CoordinatorControl::Continue
            }
            BackendCommand::Shutdown => {
                self.lifecycle.shutdown(&self.services);
                self.services.set_preview_active(false);
                self.services.ptt.shutdown();
                let _ = self.services.stop_audio_streams();
                let mumble = Arc::clone(&self.services.mumble);
                tokio::spawn(async move {
                    let _ = mumble.shutdown().await;
                });
                CoordinatorControl::Stop
            }
            BackendCommand::PingServer { endpoint } => {
                spawn_ping_server(&self.services.mumble, endpoint, events);
                CoordinatorControl::Continue
            }
            BackendCommand::SetSelfMute(muted) => {
                if let Err(err) = self.services.audio.set_self_muted(muted) {
                    events.emit(AppEvent::Notification {
                        level: NoticeLevel::Error,
                        message: err.to_string(),
                    });
                }
                self.services.mumble.voice_pipeline().set_self_mute(muted);
                if self.services.mumble.phase() == ConnectionPhase::Connected {
                    spawn_session_command(
                        &self.services.mumble,
                        BackendCommand::SetSelfMute(muted),
                        events,
                    );
                }
                CoordinatorControl::Continue
            }
            BackendCommand::SetSelfDeaf(deaf) => {
                if let Err(err) = self.services.audio.set_self_deafened(deaf) {
                    events.emit(AppEvent::Notification {
                        level: NoticeLevel::Error,
                        message: err.to_string(),
                    });
                }
                self.services.mumble.voice_pipeline().set_self_deaf(deaf);
                if self.services.mumble.phase() == ConnectionPhase::Connected {
                    spawn_session_command(
                        &self.services.mumble,
                        BackendCommand::SetSelfDeaf(deaf),
                        events,
                    );
                }
                CoordinatorControl::Continue
            }
            BackendCommand::RefreshAudioDevices => {
                spawn_refresh_audio_devices(&self.services, events);
                CoordinatorControl::Continue
            }
            BackendCommand::ApplyAudioSettings(dto) => {
                handle_apply_audio_settings(&self.services, dto, events);
                CoordinatorControl::Continue
            }
            BackendCommand::SetMasterOutputGainMillis(millis) => {
                handle_set_master_output_gain(&self.services, millis, events);
                CoordinatorControl::Continue
            }
            BackendCommand::SetParticipantGainMillis { user, gain_millis } => {
                handle_set_participant_gain(&self.services, user, gain_millis, events);
                CoordinatorControl::Continue
            }
            BackendCommand::SetParticipantMuted { user, muted } => {
                handle_set_participant_muted(&self.services, user, muted, events);
                CoordinatorControl::Continue
            }
            BackendCommand::SetPttActive(active) => {
                handle_set_ptt_active(&self.services, active, events);
                CoordinatorControl::Continue
            }
            BackendCommand::StartAudioPreview => {
                spawn_start_audio_preview(&self.services, events);
                CoordinatorControl::Continue
            }
            BackendCommand::StopAudioPreview => {
                spawn_stop_audio_preview(&self.services, events);
                CoordinatorControl::Continue
            }
            BackendCommand::GenerateClientIdentity {
                label,
                common_name,
                algorithm,
                passphrase,
            } => {
                spawn_generate_identity(
                    self.services.config_store.clone(),
                    self.services.passphrases.clone(),
                    label,
                    common_name,
                    algorithm,
                    passphrase,
                    events.clone(),
                );
                CoordinatorControl::Continue
            }
            BackendCommand::ImportClientIdentity {
                label,
                format,
                bytes,
                passphrase,
            } => {
                spawn_import_identity(
                    self.services.config_store.clone(),
                    self.services.passphrases.clone(),
                    label,
                    format,
                    bytes,
                    passphrase,
                    events.clone(),
                );
                CoordinatorControl::Continue
            }
            BackendCommand::ExportClientIdentity {
                id,
                format,
                passphrase,
            } => {
                spawn_export_identity(
                    self.services.config_store.clone(),
                    self.services.passphrases.clone(),
                    id,
                    format,
                    passphrase,
                    events.clone(),
                );
                CoordinatorControl::Continue
            }
            BackendCommand::UnlockClientIdentity { id, passphrase } => {
                spawn_unlock_identity(
                    self.services.config_store.clone(),
                    self.services.passphrases.clone(),
                    id,
                    passphrase,
                    events.clone(),
                );
                CoordinatorControl::Continue
            }
            session_cmd => {
                spawn_session_command(&self.services.mumble, session_cmd, events);
                CoordinatorControl::Continue
            }
        }
    }
}
