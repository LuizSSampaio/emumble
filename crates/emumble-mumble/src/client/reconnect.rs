//! Background session event loop and bounded exponential-backoff reconnect loop.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use emumble_core::events::{AppEvent, ConnectionPhase, NoticeLevel};
use mumble_client_protocol::voice::VoiceEvent;
use mumble_client_protocol::{ConnectError, Connection, DisconnectReason};
use tokio::sync::mpsc;
use tracing::{debug, warn};

use super::config::{CancelSignal, LiveClientCore};
use super::handshake::attempt_connect_cancellable;
use super::voice_bridge::{emit_voice_metrics, process_control_event, process_voice_event};
use crate::session::EventTranslator;
use crate::traits::{MumbleConnectRequest, MumbleError};

pub(super) async fn run_session_with_reconnect(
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
            Err(ConnectError::CertificateRejected(cert)) => {
                let _ = core.handle_certificate_rejected(
                    gen_id,
                    request.clone(),
                    &pending_slot,
                    Some(&cert),
                );
                return None;
            }
            Err(ConnectError::Rejected { reason, message }) => {
                let err = MumbleError::ServerRejected {
                    reason: format!("{reason:?}"),
                    message,
                };
                core.finish_terminal_failure(gen_id, err.to_string(), NoticeLevel::Error);
                return None;
            }
            Err(ConnectError::InvalidAddress(addr)) => {
                core.finish_terminal_failure(
                    gen_id,
                    format!("Invalid server address: {addr}"),
                    NoticeLevel::Error,
                );
                return None;
            }
            Err(err) => {
                warn!(attempt = idx + 1, total_attempts, error = %err, "reconnect attempt failed");
                let mut guard = core.lock_inner();
                if guard.generation_id == gen_id {
                    guard.state.last_error = Some(err.to_string());
                }
            }
        }
    }

    core.finish_terminal_failure(
        gen_id,
        format!("Reconnect failed after {total_attempts} attempts"),
        NoticeLevel::Error,
    );
    None
}
