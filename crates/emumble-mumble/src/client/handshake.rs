//! Low-level TLS/Mumble handshake attempt, identity resolution, and session activation.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use emumble_core::error::EmumbleError;
use emumble_core::events::{AppEvent, ConnectionPhase, NoticeLevel};
use mumble_client_protocol::voice::VoiceEvent;
use mumble_client_protocol::{
    ConnectConfig, ConnectError, Connection, PacketTap, connect_with_tap,
};
use tokio::sync::mpsc;
use tracing::warn;

use super::config::{ActiveSession, CancelSignal, LiveClientCore};
use super::voice_bridge::start_voice_for_session;
use crate::identity::LoadedClientIdentity;
use crate::session::{EventTranslator, SessionPacketTap};
use crate::tls::tofu::{PendingTofuSlot, build_protocol_cert_verifier};
use crate::traits::{MumbleConnectRequest, MumbleError};

pub(super) struct ConnectedOnce {
    pub(super) connection: Connection,
    pub(super) server_addr: SocketAddr,
    pub(super) packet_tap: Arc<SessionPacketTap>,
}

impl LiveClientCore {
    pub(super) fn resolve_request_identity(
        &self,
        request: &MumbleConnectRequest,
    ) -> Result<Option<LoadedClientIdentity>, EmumbleError> {
        let Some(ref id) = request.identity_id else {
            return Ok(None);
        };
        match self.identity_provider.resolve_identity(id) {
            Ok(Some(loaded)) => Ok(Some(loaded)),
            Ok(None) => {
                let err = MumbleError::InvalidRequest(format!("client identity '{id}' not found"));
                self.emit_notice(NoticeLevel::Error, err.to_string());
                Err(err.into())
            }
            Err(err) => {
                self.emit_notice(NoticeLevel::Error, err.to_string());
                Err(err)
            }
        }
    }

    pub(super) async fn activate_connected_session(
        &self,
        gen_id: u64,
        connected: &ConnectedOnce,
    ) -> (
        Arc<Mutex<EventTranslator>>,
        Option<mpsc::UnboundedReceiver<VoiceEvent>>,
    ) {
        let mut translator = EventTranslator::from_handle(&connected.connection.handle);
        let synced = translator.sync_from_handle(&connected.connection.handle);
        let max_bw = translator.mirror().config().max_bandwidth;
        let translator = Arc::new(Mutex::new(translator));

        {
            let mut guard = self.lock_inner();
            if guard.generation_id == gen_id {
                guard.state.phase = ConnectionPhase::Connected;
                guard.state.last_error = None;
                guard.active_session = Some(ActiveSession {
                    handle: connected.connection.handle.clone(),
                    translator: Arc::clone(&translator),
                    packet_tap: Arc::clone(&connected.packet_tap),
                });
            }
        }

        self.emit_for_gen(
            gen_id,
            AppEvent::ConnectionStateChanged(ConnectionPhase::Connected),
        );
        self.emit_for_gen(gen_id, synced);

        let voice_rx = start_voice_for_session(
            self,
            gen_id,
            &connected.connection.handle,
            connected.server_addr,
            max_bw,
        )
        .await;

        (translator, voice_rx)
    }

    pub(super) fn finish_terminal_failure(&self, gen_id: u64, message: String, level: NoticeLevel) {
        {
            let mut guard = self.lock_inner();
            if guard.generation_id != gen_id {
                return;
            }
            guard.active_session = None;
            guard.pending_request = None;
            guard.state.pending_tofu = None;
            guard.state.phase = ConnectionPhase::Disconnected;
            guard.state.active_endpoint = None;
            guard.state.username = None;
            guard.state.last_error = Some(message.clone());
        }
        self.voice_pipeline.detach_transport();
        warn!(error = %message, "mumble connection failed");
        self.emit_for_gen(gen_id, AppEvent::Notification { level, message });
        self.emit_for_gen(
            gen_id,
            AppEvent::ConnectionStateChanged(ConnectionPhase::Disconnected),
        );
    }
}

pub(super) async fn attempt_connect_cancellable(
    core: &LiveClientCore,
    cancel: &CancelSignal,
    request: &MumbleConnectRequest,
    loaded_identity: Option<LoadedClientIdentity>,
    timeout: Duration,
) -> (PendingTofuSlot, Result<ConnectedOnce, ConnectError>) {
    let (verify_cert, pending_slot) = build_protocol_cert_verifier(
        request.endpoint.clone(),
        Arc::clone(&core.tofu_store),
        Arc::clone(&core.session_pins),
    );
    let packet_tap = Arc::new(SessionPacketTap::new());
    let tap_trait: Arc<dyn PacketTap> = Arc::clone(&packet_tap) as Arc<dyn PacketTap>;

    let fut = connect_once_inner(request, loaded_identity, verify_cert, tap_trait, timeout);
    tokio::pin!(fut);

    tokio::select! {
        res = &mut fut => (pending_slot, res.map(|(connection, server_addr)| ConnectedOnce {
            connection,
            server_addr,
            packet_tap,
        })),
        () = cancel.wait() => (pending_slot, Err(ConnectError::Closed)),
    }
}

async fn connect_once_inner(
    request: &MumbleConnectRequest,
    loaded_identity: Option<LoadedClientIdentity>,
    verify_cert: mumble_client_protocol::CertVerifier,
    packet_tap: Arc<dyn PacketTap>,
    timeout: Duration,
) -> Result<(Connection, SocketAddr), ConnectError> {
    let host = request.endpoint.host();
    let port = request.endpoint.port();
    let addrs: Vec<SocketAddr> =
        tokio::time::timeout(timeout, tokio::net::lookup_host((host, port)))
            .await
            .map_err(|_| ConnectError::Timeout)?
            .map_err(ConnectError::Resolve)?
            .collect();
    let server_addr = addrs.first().copied().ok_or_else(|| {
        ConnectError::Resolve(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "no addresses found",
        ))
    })?;

    let connection = connect_with_tap(
        ConnectConfig {
            host: host.to_owned(),
            port,
            username: request.username.clone(),
            password: request.password.clone(),
            tokens: request.access_tokens.clone(),
            identity: loaded_identity.map(LoadedClientIdentity::into_client_identity),
            verify_cert,
            login_timeout: timeout,
        },
        None,
        Some(packet_tap),
    )
    .await?;

    Ok((connection, server_addr))
}
