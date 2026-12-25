//! Connection lifecycle entrypoints: `connect_fresh`, `connect_internal`, and `disconnect_active`.

use std::sync::Arc;
use std::time::Duration;

use emumble_core::error::EmumbleError;
use emumble_core::events::{AppEvent, ConnectionPhase, NoticeLevel};
use mumble_client_protocol::ConnectError;

use super::config::{CancelSignal, LiveClientCore};
use super::handshake::attempt_connect_cancellable;
use super::reconnect::run_session_with_reconnect;
use crate::traits::{MumbleConnectRequest, MumbleError};

impl LiveClientCore {
    pub(super) async fn connect_fresh(
        self: &Arc<Self>,
        request: MumbleConnectRequest,
    ) -> Result<(), EmumbleError> {
        if let Err(err) = request.validate() {
            let msg = err.to_string();
            {
                let mut guard = self.lock_inner();
                guard.state.last_error = Some(msg.clone());
            }
            self.emit_notice(NoticeLevel::Error, msg);
            return Err(err.into());
        }
        self.connect_internal(request, true).await
    }

    pub(super) async fn connect_internal(
        self: &Arc<Self>,
        request: MumbleConnectRequest,
        clear_pins: bool,
    ) -> Result<(), EmumbleError> {
        let loaded_identity = self.resolve_request_identity(&request)?;

        let (gen_id, cancel, old_cancel, old_session) = {
            let mut guard = self.lock_inner();
            guard.generation_id = guard.generation_id.wrapping_add(1);
            let gen_id = guard.generation_id;
            let cancel = Arc::new(CancelSignal::new());
            let old_cancel = std::mem::replace(&mut guard.cancel, Arc::clone(&cancel));
            let old_session = guard.active_session.take();
            guard.pending_request = None;
            guard.state.pending_tofu = None;
            guard.state.phase = ConnectionPhase::Connecting;
            guard.state.active_endpoint = Some(request.endpoint.clone());
            guard.state.username = Some(request.username.clone());
            guard.state.last_error = None;
            (gen_id, cancel, old_cancel, old_session)
        };

        old_cancel.cancel();
        if let Some(session) = old_session {
            session.handle.disconnect();
        }
        self.voice_pipeline.detach_transport();
        if clear_pins {
            self.clear_session_pins();
        }

        self.emit_for_gen(
            gen_id,
            AppEvent::ConnectionStateChanged(ConnectionPhase::Connecting),
        );

        let timeout = self.config_snapshot().connect_timeout;
        let (pending_slot, res) =
            attempt_connect_cancellable(self, &cancel, &request, loaded_identity, timeout).await;

        if cancel.is_cancelled() || self.current_generation() != gen_id {
            if let Ok(connected) = res {
                connected.connection.handle.disconnect();
            }
            return Err(MumbleError::ConnectionFailed("connection cancelled".to_owned()).into());
        }

        match res {
            Ok(connected) => {
                let (translator, voice_rx) =
                    self.activate_connected_session(gen_id, &connected).await;
                let core = Arc::clone(self);
                tokio::spawn(async move {
                    run_session_with_reconnect(
                        core,
                        gen_id,
                        cancel,
                        request,
                        connected.connection,
                        translator,
                        voice_rx,
                    )
                    .await;
                });
                Ok(())
            }
            Err(ConnectError::CertificateRejected(cert)) => Err(self
                .handle_certificate_rejected(gen_id, request, &pending_slot, Some(&cert))
                .into()),
            Err(ConnectError::Rejected { reason, message }) => {
                let err = MumbleError::ServerRejected {
                    reason: format!("{reason:?}"),
                    message,
                };
                self.finish_terminal_failure(gen_id, err.to_string(), NoticeLevel::Error);
                Err(err.into())
            }
            Err(err) => {
                let mumble_err = MumbleError::ConnectionFailed(err.to_string());
                self.finish_terminal_failure(gen_id, mumble_err.to_string(), NoticeLevel::Error);
                Err(mumble_err.into())
            }
        }
    }

    pub(super) async fn disconnect_active(self: &Arc<Self>) -> Result<(), EmumbleError> {
        let (gen_id, old_cancel, old_session, was_active) = {
            let mut guard = self.lock_inner();
            guard.generation_id = guard.generation_id.wrapping_add(1);
            let gen_id = guard.generation_id;
            let old_cancel = std::mem::replace(&mut guard.cancel, Arc::new(CancelSignal::new()));
            let old_session = guard.active_session.take();
            let was_active = guard.state.phase != ConnectionPhase::Disconnected
                || guard.state.pending_tofu.is_some();
            guard.pending_request = None;
            guard.state.pending_tofu = None;
            guard.state.active_endpoint = None;
            guard.state.username = None;
            guard.state.last_error = None;
            if was_active {
                guard.state.phase = ConnectionPhase::Disconnecting;
            }
            (gen_id, old_cancel, old_session, was_active)
        };

        old_cancel.cancel();
        self.voice_pipeline.detach_transport();
        self.clear_session_pins();

        if was_active {
            self.emit_for_gen(
                gen_id,
                AppEvent::ConnectionStateChanged(ConnectionPhase::Disconnecting),
            );
        }

        if let Some(session) = old_session {
            session.handle.disconnect();
            let _ =
                tokio::time::timeout(Duration::from_millis(2500), session.handle.closed()).await;
        }

        if was_active {
            {
                let mut guard = self.lock_inner();
                if guard.generation_id == gen_id {
                    guard.state.phase = ConnectionPhase::Disconnected;
                }
            }
            self.emit_for_gen(
                gen_id,
                AppEvent::ConnectionStateChanged(ConnectionPhase::Disconnected),
            );
        }

        Ok(())
    }
}
