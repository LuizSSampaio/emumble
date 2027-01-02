//! Connection lifecycle, TLS/Mumble handshake attempt, and bounded reconnect loop.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use emumble_core::error::EmumbleError;
use emumble_core::events::{AppEvent, ConnectionPhase, NoticeLevel};
use mumble_client_protocol::voice::VoiceEvent;
use mumble_client_protocol::{
    ConnectConfig, ConnectError, Connection, DisconnectReason, PacketTap, connect_with_tap,
};
use tokio::sync::mpsc;
use tracing::{debug, warn};

use super::voice_bridge::{
    emit_voice_metrics, process_control_event, process_voice_event, start_voice_for_session,
};
use super::{ActiveSession, CancelSignal, LiveClientCore};
use crate::identity::LoadedClientIdentity;
use crate::session::{EventTranslator, SessionPacketTap};
use crate::tls::tofu::{PendingTofuSlot, build_protocol_cert_verifier};
use crate::traits::{MumbleConnectRequest, MumbleError};

struct ConnectedOnce {
    connection: Connection,
    server_addr: SocketAddr,
    packet_tap: Arc<SessionPacketTap>,
}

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

        let cancel = Arc::new(CancelSignal::new());
        let outcome = self.begin_reset(Arc::clone(&cancel), clear_pins, true, |guard, _| {
            guard.state.phase = ConnectionPhase::Connecting;
            guard.state.active_endpoint = Some(request.endpoint.clone());
            guard.state.username = Some(request.username.clone());
            guard.state.last_error = None;
        });
        let gen_id = outcome.gen_id;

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
                let task = tokio::spawn(async move {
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
                let mut guard = self.lock_inner();
                if guard.generation_id == gen_id {
                    guard.session_task = Some(task);
                } else {
                    task.abort();
                }
                Ok(())
            }
            Err(err) => match self.handle_connect_rejection(gen_id, &request, &pending_slot, err) {
                Ok(mumble_err) => Err(mumble_err.into()),
                Err(other) => {
                    let mumble_err = MumbleError::ConnectionFailed(other.to_string());
                    self.finish_terminal_failure(
                        gen_id,
                        mumble_err.to_string(),
                        NoticeLevel::Error,
                    );
                    Err(mumble_err.into())
                }
            },
        }
    }

    pub(super) async fn disconnect_active(self: &Arc<Self>) -> Result<(), EmumbleError> {
        let outcome = self.begin_reset(
            Arc::new(CancelSignal::new()),
            true,
            false,
            |guard, was_active| {
                guard.state.active_endpoint = None;
                guard.state.username = None;
                guard.state.last_error = None;
                guard.state.phase = if was_active {
                    ConnectionPhase::Disconnecting
                } else {
                    ConnectionPhase::Disconnected
                };
            },
        );
        let gen_id = outcome.gen_id;

        if outcome.was_active {
            self.emit_for_gen(
                gen_id,
                AppEvent::ConnectionStateChanged(ConnectionPhase::Disconnecting),
            );
        }

        if let Some(session) = outcome.old_session {
            session.handle.disconnect();
            let _ =
                tokio::time::timeout(Duration::from_millis(2500), session.handle.closed()).await;
        }
        if let Some(task) = outcome.old_task {
            let _ = tokio::time::timeout(Duration::from_millis(500), task).await;
        }

        if outcome.was_active {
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

    fn resolve_request_identity(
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

    fn handle_connect_rejection(
        self: &Arc<Self>,
        gen_id: u64,
        request: &MumbleConnectRequest,
        pending_slot: &PendingTofuSlot,
        err: ConnectError,
    ) -> Result<MumbleError, ConnectError> {
        match err {
            ConnectError::CertificateRejected(cert) => Ok(self.handle_certificate_rejected(
                gen_id,
                request.clone(),
                pending_slot,
                Some(&cert),
            )),
            ConnectError::Rejected { reason, message } => {
                let mumble_err = MumbleError::ServerRejected {
                    reason: format!("{reason:?}"),
                    message,
                };
                self.finish_terminal_failure(gen_id, mumble_err.to_string(), NoticeLevel::Error);
                Ok(mumble_err)
            }
            other => Err(other),
        }
    }

    async fn activate_connected_session(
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

    fn finish_terminal_failure(&self, gen_id: u64, message: String, level: NoticeLevel) {
        {
            let mut guard = self.lock_inner();
            if guard.generation_id != gen_id {
                return;
            }
            guard.active_session = None;
            guard.session_task = None;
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

async fn attempt_connect_cancellable(
    core: &LiveClientCore,
    cancel: &CancelSignal,
    request: &MumbleConnectRequest,
    loaded_identity: Option<LoadedClientIdentity>,
    timeout: Duration,
) -> (PendingTofuSlot, Result<ConnectedOnce, ConnectError>) {
    let (verify_cert, pending_slot) = build_protocol_cert_verifier(
        request.endpoint.clone(),
        Arc::clone(&core.tofu_store),
        core.session_pins.clone(),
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

async fn run_session_with_reconnect(
    core: Arc<LiveClientCore>,
    gen_id: u64,
    cancel: Arc<CancelSignal>,
    request: MumbleConnectRequest,
    mut connection: Connection,
    mut translator: Arc<Mutex<EventTranslator>>,
    mut voice_rx: Option<mpsc::UnboundedReceiver<VoiceEvent>>,
) {
    loop {
        let reason = run_event_loop(
            &core,
            gen_id,
            &cancel,
            &mut connection,
            &translator,
            &mut voice_rx,
        )
        .await;

        {
            let mut guard = core.lock_inner();
            if guard.generation_id == gen_id {
                guard.active_session = None;
            }
        }
        core.voice_pipeline.detach_transport();

        if cancel.is_cancelled() || core.current_generation() != gen_id {
            return;
        }

        match reason {
            DisconnectReason::Requested => {
                let mut guard = core.lock_inner();
                if guard.generation_id == gen_id
                    && guard.state.phase != ConnectionPhase::Disconnected
                {
                    guard.state.phase = ConnectionPhase::Disconnected;
                    guard.state.active_endpoint = None;
                    guard.state.username = None;
                    guard.session_task = None;
                    drop(guard);
                    core.emit_for_gen(
                        gen_id,
                        AppEvent::ConnectionStateChanged(ConnectionPhase::Disconnected),
                    );
                }
                return;
            }
            DisconnectReason::Kicked { reason, ban, .. } => {
                let action = if ban { "Banned" } else { "Kicked" };
                let detail = reason.unwrap_or_else(|| "no reason given".to_owned());
                core.finish_terminal_failure(
                    gen_id,
                    format!("{action} by server: {detail}"),
                    NoticeLevel::Error,
                );
                return;
            }
            DisconnectReason::Closed | DisconnectReason::Timeout | DisconnectReason::Error(_) => {
                let Some(next) = try_reconnect(&core, gen_id, &cancel, &request, &reason).await
                else {
                    return;
                };
                connection = next.0;
                translator = next.1;
                voice_rx = next.2;
            }
        }
    }
}

async fn run_event_loop(
    core: &LiveClientCore,
    gen_id: u64,
    cancel: &CancelSignal,
    connection: &mut Connection,
    translator: &Arc<Mutex<EventTranslator>>,
    voice_rx: &mut Option<mpsc::UnboundedReceiver<VoiceEvent>>,
) -> DisconnectReason {
    let metrics_period = core
        .config_snapshot()
        .metrics_interval
        .max(Duration::from_millis(50));
    let mut metrics_tick = tokio::time::interval(metrics_period);
    metrics_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let _ = metrics_tick.tick().await;

    loop {
        if cancel.is_cancelled() || core.current_generation() != gen_id {
            return DisconnectReason::Requested;
        }
        tokio::select! {
            () = cancel.wait() => return DisconnectReason::Requested,
            ctrl = connection.events.recv() => match ctrl {
                Some(ev) => {
                    if let Some(reason) = process_control_event(core, gen_id, &connection.handle, translator, ev) {
                        return reason;
                    }
                }
                None => return DisconnectReason::Closed,
            },
            voice = recv_voice_opt(voice_rx) => match voice {
                Some(ev) => process_voice_event(core, gen_id, ev),
                None => { *voice_rx = None; }
            },
            _ = metrics_tick.tick() => emit_voice_metrics(core, gen_id),
        }
    }
}

async fn recv_voice_opt(
    rx: &mut Option<mpsc::UnboundedReceiver<VoiceEvent>>,
) -> Option<VoiceEvent> {
    match rx.as_mut() {
        Some(channel) => channel.recv().await,
        None => std::future::pending().await,
    }
}

async fn try_reconnect(
    core: &Arc<LiveClientCore>,
    gen_id: u64,
    cancel: &CancelSignal,
    request: &MumbleConnectRequest,
    trigger: &DisconnectReason,
) -> Option<(
    Connection,
    Arc<Mutex<EventTranslator>>,
    Option<mpsc::UnboundedReceiver<VoiceEvent>>,
)> {
    let cfg = core.config_snapshot();
    if cfg.reconnect_backoff.is_empty() {
        core.finish_terminal_failure(gen_id, format!("{trigger:?}"), NoticeLevel::Error);
        return None;
    }

    {
        let mut guard = core.lock_inner();
        if guard.generation_id != gen_id {
            return None;
        }
        guard.state.phase = ConnectionPhase::Reconnecting;
        guard.state.last_error = Some(format!("{trigger:?}"));
    }
    core.emit_for_gen(
        gen_id,
        AppEvent::Notification {
            level: NoticeLevel::Warning,
            message: format!("Connection lost ({trigger:?}); reconnecting..."),
        },
    );
    core.emit_for_gen(
        gen_id,
        AppEvent::ConnectionStateChanged(ConnectionPhase::Reconnecting),
    );

    let total_attempts = cfg.reconnect_backoff.len();
    for (idx, delay) in cfg.reconnect_backoff.into_iter().enumerate() {
        debug!(
            attempt = idx + 1,
            total_attempts,
            ?delay,
            "waiting before reconnect"
        );
        tokio::select! {
            () = cancel.wait() => return None,
            () = tokio::time::sleep(delay) => {}
        }
        if cancel.is_cancelled() || core.current_generation() != gen_id {
            return None;
        }

        let loaded_identity = match core.resolve_request_identity(request) {
            Ok(id) => id,
            Err(err) => {
                core.finish_terminal_failure(gen_id, err.to_string(), NoticeLevel::Error);
                return None;
            }
        };

        let (pending_slot, res) = attempt_connect_cancellable(
            core,
            cancel,
            request,
            loaded_identity,
            cfg.connect_timeout,
        )
        .await;

        if cancel.is_cancelled() || core.current_generation() != gen_id {
            if let Ok(connected) = res {
                connected.connection.handle.disconnect();
            }
            return None;
        }

        match res {
            Ok(connected) => {
                let (translator, voice_rx) =
                    core.activate_connected_session(gen_id, &connected).await;
                return Some((connected.connection, translator, voice_rx));
            }
            Err(err) => match core.handle_connect_rejection(gen_id, request, &pending_slot, err) {
                Ok(_) => return None,
                Err(ConnectError::InvalidAddress(addr)) => {
                    core.finish_terminal_failure(
                        gen_id,
                        format!("Invalid server address: {addr}"),
                        NoticeLevel::Error,
                    );
                    return None;
                }
                Err(other) => {
                    warn!(attempt = idx + 1, total_attempts, error = %other, "reconnect attempt failed");
                    let mut guard = core.lock_inner();
                    if guard.generation_id == gen_id {
                        guard.state.last_error = Some(other.to_string());
                    }
                }
            },
        }
    }

    core.finish_terminal_failure(
        gen_id,
        format!("Reconnect failed after {total_attempts} attempts"),
        NoticeLevel::Error,
    );
    None
}
