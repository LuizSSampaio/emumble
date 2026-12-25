//! `MumbleClient` implementation for [`StubMumbleClient`].

use emumble_core::error::EmumbleError;
use emumble_core::events::{AppEvent, ConnectionPhase, NoticeLevel};
use emumble_core::ids::ServerEndpointKey;
use tracing::debug;

use super::StubMumbleClient;
use crate::traits::types::{
    BoxFuture, MumbleClient, MumbleClientState, MumbleConnectRequest, MumbleError, ServerPingInfo,
    TofuResolution,
};

fn normalize_fingerprint_hex(raw: &str) -> Result<String, MumbleError> {
    let cleaned: String = raw.trim().chars().filter(|&c| c != ':').collect();
    if cleaned.is_empty()
        || !cleaned.len().is_multiple_of(2)
        || !cleaned.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(MumbleError::InvalidRequest(
            "SHA-256 fingerprint must be non-empty even-length hexadecimal".to_owned(),
        ));
    }
    Ok(cleaned.to_ascii_lowercase())
}

impl MumbleClient for StubMumbleClient {
    fn state(&self) -> MumbleClientState {
        self.lock_state().clone()
    }

    fn phase(&self) -> ConnectionPhase {
        self.lock_state().phase
    }

    fn connect(&self, request: MumbleConnectRequest) -> BoxFuture<'_, Result<(), EmumbleError>> {
        Box::pin(async move {
            if let Err(err) = request.validate() {
                let msg = err.to_string();
                {
                    let mut state = self.lock_state();
                    state.last_error = Some(msg.clone());
                }
                self.emit(AppEvent::Notification {
                    level: NoticeLevel::Error,
                    message: msg,
                });
                return Err(err.into());
            }

            {
                let mut state = self.lock_state();
                state.phase = ConnectionPhase::Connecting;
                state.active_endpoint = Some(request.endpoint.clone());
                state.username = Some(request.username.clone());
                state.pending_tofu = None;
                state.last_error = None;
            }
            self.emit(AppEvent::ConnectionStateChanged(
                ConnectionPhase::Connecting,
            ));

            debug!(
                endpoint = ?request.endpoint,
                username = %request.username,
                access_token_count = request.access_tokens.len(),
                identity_id = ?request.identity_id,
                "stub mumble connect invoked"
            );

            let err = MumbleError::Unimplemented("connect");
            let msg = err.to_string();
            {
                let mut state = self.lock_state();
                state.phase = ConnectionPhase::Disconnected;
                state.last_error = Some(msg.clone());
            }
            self.emit(AppEvent::Notification {
                level: NoticeLevel::Warning,
                message: msg,
            });
            self.emit(AppEvent::ConnectionStateChanged(
                ConnectionPhase::Disconnected,
            ));
            Err(err.into())
        })
    }

    fn disconnect(&self) -> BoxFuture<'_, Result<(), EmumbleError>> {
        Box::pin(async {
            let was_active = {
                let mut state = self.lock_state();
                let active =
                    state.phase != ConnectionPhase::Disconnected || state.pending_tofu.is_some();
                state.phase = ConnectionPhase::Disconnected;
                state.active_endpoint = None;
                state.username = None;
                state.pending_tofu = None;
                active
            };
            debug!("stub mumble disconnect invoked");
            if was_active {
                self.emit(AppEvent::ConnectionStateChanged(
                    ConnectionPhase::Disconnected,
                ));
            } else {
                self.emit(AppEvent::Notification {
                    level: NoticeLevel::Info,
                    message: "stub mumble disconnect invoked while disconnected".to_owned(),
                });
            }
            Err(MumbleError::Unimplemented("disconnect").into())
        })
    }

    fn resolve_tofu(&self, decision: TofuResolution) -> BoxFuture<'_, Result<(), EmumbleError>> {
        Box::pin(async move {
            let (notification, err) = {
                let mut state = self.lock_state();
                let Some(pending) = state.pending_tofu.as_ref() else {
                    return Err(MumbleError::NoPendingTofu(decision.endpoint).into());
                };
                if pending.endpoint != decision.endpoint {
                    return Err(MumbleError::NoPendingTofu(decision.endpoint).into());
                }

                let expected_sha256 = normalize_fingerprint_hex(&pending.cert.sha256_hex)?;
                let actual_sha256 = normalize_fingerprint_hex(&decision.sha256_hex)?;
                if actual_sha256 != expected_sha256 {
                    return Err(MumbleError::TofuFingerprintMismatch {
                        endpoint: decision.endpoint,
                        expected_sha256,
                        actual_sha256,
                    }
                    .into());
                }

                state.pending_tofu = None;
                if !decision.accept {
                    let err = MumbleError::TofuRejected(decision.endpoint);
                    let msg = err.to_string();
                    state.phase = ConnectionPhase::Disconnected;
                    state.active_endpoint = None;
                    state.username = None;
                    state.last_error = Some(msg.clone());
                    (
                        AppEvent::Notification {
                            level: NoticeLevel::Info,
                            message: msg,
                        },
                        err,
                    )
                } else {
                    let err = MumbleError::Unimplemented("connect");
                    let msg = format!(
                        "TOFU certificate accepted (remember={}), but {err}",
                        decision.remember
                    );
                    state.phase = ConnectionPhase::Disconnected;
                    state.last_error = Some(msg.clone());
                    (
                        AppEvent::Notification {
                            level: NoticeLevel::Warning,
                            message: msg,
                        },
                        err,
                    )
                }
            };

            self.emit(notification);
            self.emit(AppEvent::ConnectionStateChanged(
                ConnectionPhase::Disconnected,
            ));
            Err(err.into())
        })
    }

    fn ping_server(
        &self,
        endpoint: ServerEndpointKey,
    ) -> BoxFuture<'_, Result<ServerPingInfo, EmumbleError>> {
        Box::pin(async move {
            debug!(?endpoint, "stub mumble ping_server invoked");
            Err(MumbleError::Unimplemented("ping_server").into())
        })
    }
}
