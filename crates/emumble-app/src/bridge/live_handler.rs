//! Phase 2 live backend command handler delegating asynchronously to [`LiveServices`].

use std::sync::Arc;

use emumble_core::BackendCommand;
use tokio::task::AbortHandle;
use tracing::debug;

use crate::services::LiveServices;

use super::handler::{BackendHandler, CoordinatorControl};
use super::identity_access::{spawn_export_identity, spawn_unlock_identity};
use super::identity_ops::{spawn_generate_identity, spawn_import_identity};
use super::live_ops::{
    ConnectParams, spawn_connect, spawn_disconnect, spawn_ping_server, spawn_session_command,
    spawn_tofu_decision,
};
use super::waker::EventEmitter;

/// Non-blocking Phase 2 [`BackendHandler`] wired to [`LiveServices`].
///
/// Spawns asynchronous protocol, UDP ping, session control, and client identity tasks
/// via `tokio::spawn` so the coordinator loop and `rune` UI thread never block.
#[derive(Debug)]
pub struct LiveBackendHandler {
    services: LiveServices,
    forwarder_started: bool,
    active_lifecycle_task: Option<AbortHandle>,
}

impl LiveBackendHandler {
    /// Creates a live backend handler backed by `services`.
    pub fn with_services(services: LiveServices) -> Self {
        Self {
            services,
            forwarder_started: false,
            active_lifecycle_task: None,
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
            tokio::spawn(async move {
                while let Some(ev) = rx.recv().await {
                    let _ = emitter.emit(ev);
                }
            });
        }
    }

    fn abort_pending_lifecycle(&mut self) {
        if let Some(handle) = self.active_lifecycle_task.take() {
            handle.abort();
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
                    &mut self.active_lifecycle_task,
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
                self.abort_pending_lifecycle();
                spawn_disconnect(&self.services.mumble, events);
                CoordinatorControl::Continue
            }
            BackendCommand::TofuDecision {
                endpoint,
                sha256_hex,
                remember,
                accept,
            } => {
                spawn_tofu_decision(
                    &self.services.mumble,
                    &mut self.active_lifecycle_task,
                    endpoint,
                    sha256_hex,
                    remember,
                    accept,
                    events,
                );
                CoordinatorControl::Continue
            }
            BackendCommand::Shutdown => {
                self.abort_pending_lifecycle();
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
