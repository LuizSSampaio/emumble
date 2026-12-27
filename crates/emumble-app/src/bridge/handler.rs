//! Backend command handler trait and honest Phase 1 default implementation.

use emumble_core::{AppEvent, BackendCommand, ConnectionPhase, NoticeLevel, ServerEndpointKey};
use emumble_mumble::MumbleConnectRequest;
use tracing::debug;

use crate::services::Phase1Services;

use super::waker::EventEmitter;

/// Control decision returned by [`BackendHandler::handle_command`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoordinatorControl {
    Continue,
    Stop,
}

/// Handles commands on the background `tokio` coordinator task and emits [`AppEvent`]s.
pub trait BackendHandler: Send + 'static {
    fn handle_command(&mut self, cmd: BackendCommand, events: &EventEmitter) -> CoordinatorControl;
}

/// Honest Phase 1 backend handler that holds the four decoupled domain service stubs,
/// validates commands, and never fabricates a `Connected` state.
#[derive(Debug, Default)]
pub struct DefaultBackendHandler {
    phase: ConnectionPhase,
    services: Phase1Services,
}

impl DefaultBackendHandler {
    /// Creates a handler wired to the supplied [`Phase1Services`].
    pub fn with_services(services: Phase1Services) -> Self {
        Self {
            phase: ConnectionPhase::Disconnected,
            services,
        }
    }

    /// Returns a reference to the wired Phase 1 domain services.
    pub fn services(&self) -> &Phase1Services {
        &self.services
    }
}

pub(super) fn is_valid_even_hex(raw: &str) -> bool {
    !raw.is_empty() && raw.len().is_multiple_of(2) && raw.bytes().all(|b| b.is_ascii_hexdigit())
}

impl BackendHandler for DefaultBackendHandler {
    fn handle_command(&mut self, cmd: BackendCommand, events: &EventEmitter) -> CoordinatorControl {
        debug!(command = ?cmd, "backend received command");

        match cmd {
            BackendCommand::Connect {
                bookmark_id,
                endpoint,
                username,
                password,
                identity_id,
            } => {
                debug!(
                    ?bookmark_id,
                    ?endpoint,
                    ?username,
                    has_password = password.is_some(),
                    ?identity_id,
                    "handling connect command"
                );

                let normalized_endpoint =
                    match ServerEndpointKey::new(&endpoint.host, endpoint.port) {
                        Ok(valid) => valid,
                        Err(err) => {
                            events.emit(AppEvent::Notification {
                                level: NoticeLevel::Error,
                                message: format!("Invalid server endpoint: {err}"),
                            });
                            return CoordinatorControl::Continue;
                        }
                    };

                let mut connect_req =
                    MumbleConnectRequest::new(normalized_endpoint.clone(), username);
                if let Some(pw) = password {
                    connect_req = connect_req.with_password(pw);
                }
                if let Some(id) = identity_id {
                    connect_req = connect_req.with_identity(id);
                }
                if let Err(err) = connect_req.validate() {
                    debug!(error = %err, "rejected invalid connect command");
                    events.emit(AppEvent::Notification {
                        level: NoticeLevel::Error,
                        message: "Username cannot be empty or contain control characters."
                            .to_owned(),
                    });
                    return CoordinatorControl::Continue;
                }

                debug!(services = ?self.services, "phase 1 services inspected for connect");
                self.phase = ConnectionPhase::Connecting;
                events.emit(AppEvent::ConnectionStateChanged(
                    ConnectionPhase::Connecting,
                ));
                events.emit(AppEvent::Notification {
                    level: NoticeLevel::Warning,
                    message: format!(
                        "Live Mumble connections are not implemented in Phase 1 (target: {normalized_endpoint})."
                    ),
                });
                self.phase = ConnectionPhase::Disconnected;
                events.emit(AppEvent::ConnectionStateChanged(
                    ConnectionPhase::Disconnected,
                ));
                CoordinatorControl::Continue
            }
            BackendCommand::Disconnect => {
                debug!(phase = ?self.phase, "handling disconnect command");
                if self.phase != ConnectionPhase::Disconnected {
                    self.phase = ConnectionPhase::Disconnecting;
                    events.emit(AppEvent::ConnectionStateChanged(
                        ConnectionPhase::Disconnecting,
                    ));
                    self.phase = ConnectionPhase::Disconnected;
                }
                events.emit(AppEvent::ConnectionStateChanged(
                    ConnectionPhase::Disconnected,
                ));
                CoordinatorControl::Continue
            }
            BackendCommand::TofuDecision {
                endpoint,
                sha256_hex,
                remember,
                accept,
            } => {
                let normalized_endpoint =
                    match ServerEndpointKey::new(&endpoint.host, endpoint.port) {
                        Ok(valid) => valid,
                        Err(err) => {
                            events.emit(AppEvent::Notification {
                                level: NoticeLevel::Error,
                                message: format!("Invalid server endpoint: {err}"),
                            });
                            return CoordinatorControl::Continue;
                        }
                    };

                if !is_valid_even_hex(&sha256_hex) {
                    events.emit(AppEvent::Notification {
                        level: NoticeLevel::Error,
                        message: "Invalid certificate SHA-256 fingerprint.".to_owned(),
                    });
                    return CoordinatorControl::Continue;
                }

                if accept {
                    events.emit(AppEvent::Notification {
                        level: NoticeLevel::Warning,
                        message: format!(
                            "Certificate accepted for {normalized_endpoint} (remember={remember}); live TLS connections are not implemented in Phase 1."
                        ),
                    });
                } else {
                    events.emit(AppEvent::Notification {
                        level: NoticeLevel::Info,
                        message: format!("Certificate rejected for {normalized_endpoint}."),
                    });
                }

                self.phase = ConnectionPhase::Disconnected;
                events.emit(AppEvent::ConnectionStateChanged(
                    ConnectionPhase::Disconnected,
                ));
                CoordinatorControl::Continue
            }
            BackendCommand::Shutdown => {
                debug!(phase = ?self.phase, "handling shutdown command");
                if self.phase != ConnectionPhase::Disconnected {
                    self.phase = ConnectionPhase::Disconnecting;
                    events.emit(AppEvent::ConnectionStateChanged(
                        ConnectionPhase::Disconnecting,
                    ));
                    self.phase = ConnectionPhase::Disconnected;
                    events.emit(AppEvent::ConnectionStateChanged(
                        ConnectionPhase::Disconnected,
                    ));
                }
                CoordinatorControl::Stop
            }
            _ => CoordinatorControl::Continue,
        }
    }
}
