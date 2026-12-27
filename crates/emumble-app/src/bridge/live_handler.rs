//! Live backend command handler delegating asynchronously to [`LiveServices`].

use std::sync::{Arc, Mutex};

use emumble_core::BackendCommand;
use tracing::debug;

use crate::services::LiveServices;

use super::audio_ops::{
    handle_apply_audio_settings, handle_set_master_output_gain, handle_set_participant_gain,
    handle_set_participant_muted, handle_set_ptt_active, spawn_refresh_audio_devices,
    spawn_start_audio_preview, spawn_stop_audio_preview,
};
use super::bookmark_ops::try_handle_bookmark_command;
use super::capture_ops::spawn_refresh_capture_sources;
use super::fallback::FallbackState;
use super::handler::{BackendHandler, CoordinatorControl};
use super::identity_access::{spawn_export_identity, spawn_unlock_identity};
use super::identity_ops::{spawn_generate_identity, spawn_import_identity};
use super::identity_remove::spawn_remove_identity;
use super::live_forwarder::{handle_self_audio_flag, perform_live_shutdown, spawn_live_forwarders};
use super::live_ops::{
    ConnectParams, LifecycleQueue, spawn_connect, spawn_disconnect, spawn_ping_server,
    spawn_session_command, spawn_tofu_decision,
};
use super::settings_ops::try_handle_settings_command;
use super::update_ops::try_handle_update_command;
use super::vdo_ops::try_handle_vdo_command;
use super::waker::EventEmitter;

/// Non-blocking [`BackendHandler`] wired to [`LiveServices`].
///
/// Spawns asynchronous Mumble, UDP ping, session, audio, media, VDO.ninja, and identity tasks
/// via `tokio::spawn` / `spawn_blocking` so the coordinator loop and `rune` UI thread never block.
#[derive(Debug)]
pub struct LiveBackendHandler {
    services: LiveServices,
    forwarder_started: bool,
    shutdown_dispatched: bool,
    lifecycle: LifecycleQueue,
    fallback: Arc<Mutex<FallbackState>>,
}

impl LiveBackendHandler {
    /// Creates a live backend handler backed by `services`.
    pub fn with_services(services: LiveServices) -> Self {
        Self {
            services,
            forwarder_started: false,
            shutdown_dispatched: false,
            lifecycle: LifecycleQueue::default(),
            fallback: Arc::new(Mutex::new(FallbackState::default())),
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
        spawn_live_forwarders(&self.services, events);
    }

    fn perform_shutdown(&mut self) {
        if self.shutdown_dispatched {
            return;
        }
        self.shutdown_dispatched = true;
        self.lifecycle.shutdown(&self.services);
        perform_live_shutdown(&self.services);
    }
}

impl Drop for LiveBackendHandler {
    fn drop(&mut self) {
        self.perform_shutdown();
    }
}

impl BackendHandler for LiveBackendHandler {
    fn handle_command(&mut self, cmd: BackendCommand, events: &EventEmitter) -> CoordinatorControl {
        debug!(command = ?cmd, "live backend received command");
        self.ensure_forwarder(events);

        let cmd = match try_handle_bookmark_command(&self.services, &self.fallback, cmd, events) {
            Some(cmd) => cmd,
            None => return CoordinatorControl::Continue,
        };
        let cmd = match try_handle_settings_command(&self.services, &self.fallback, cmd, events) {
            Some(cmd) => cmd,
            None => return CoordinatorControl::Continue,
        };
        let cmd = match try_handle_update_command(&self.services, cmd, events) {
            Some(cmd) => cmd,
            None => return CoordinatorControl::Continue,
        };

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
                self.perform_shutdown();
                CoordinatorControl::Stop
            }
            BackendCommand::PingServer { endpoint } => {
                spawn_ping_server(&self.services.mumble, endpoint, events);
                CoordinatorControl::Continue
            }
            BackendCommand::SetSelfMute(muted) => {
                handle_self_audio_flag(&self.services, true, muted, events);
                CoordinatorControl::Continue
            }
            BackendCommand::SetSelfDeaf(deaf) => {
                handle_self_audio_flag(&self.services, false, deaf, events);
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
            BackendCommand::RemoveClientIdentity { id } => {
                spawn_remove_identity(
                    self.services.config_store.clone(),
                    self.services.passphrases.clone(),
                    id,
                    events.clone(),
                );
                CoordinatorControl::Continue
            }
            BackendCommand::RefreshCaptureSources => {
                spawn_refresh_capture_sources(&self.services, events);
                CoordinatorControl::Continue
            }
            other => {
                if let Some(session_cmd) = try_handle_vdo_command(&self.services, other, events) {
                    spawn_session_command(&self.services.mumble, session_cmd, events);
                }
                CoordinatorControl::Continue
            }
        }
    }
}
