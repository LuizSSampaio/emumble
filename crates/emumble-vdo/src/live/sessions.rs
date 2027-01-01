//! Room join, peer config cache, and shared signaling connect helpers.

mod publish;
mod subscribe;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use emumble_core::error::EmumbleError;
use tokio::sync::broadcast;

use super::coordinator::LiveVdoCoordinator;
use super::peer_handlers::spawn_signaling_event_loop;
use super::state::CoordinatorInner;
use crate::protocol::crypto::hash_room_for_mode;
use crate::protocol::sanitize::{DEFAULT_SALT, PasswordMode};
use crate::protocol::wire::InboundSignalMessage;
use crate::signaling::{ReconnectPolicy, SignalingClient, SignalingEvent};
use crate::traits::{VdoError, VdoRoomId, VdoSignalingConfig, VdoSignalingState};
use crate::webrtc::config::WebRtcPeerConfig;

const JOIN_ACK_TIMEOUT: Duration = Duration::from_secs(1);
const PEER_CFG_TTL: Duration = Duration::from_secs(300);
const PEER_CFG_FALLBACK_TTL: Duration = Duration::from_secs(10);

fn peer_cfg_ttl(
    config: &VdoSignalingConfig,
    peer_cfg: &WebRtcPeerConfig,
    turn_discovery: bool,
) -> Duration {
    if turn_discovery && config.ice_servers.is_empty() && !peer_cfg.allow_loopback {
        let has_turn = peer_cfg.ice_servers.iter().any(|s| {
            s.urls.iter().any(|u| {
                let low = u.to_ascii_lowercase();
                low.starts_with("turn:") || low.starts_with("turns:")
            })
        });
        if !has_turn {
            return PEER_CFG_FALLBACK_TTL;
        }
    }
    PEER_CFG_TTL
}

pub(super) async fn ensure_peer_config(
    inner: &Arc<CoordinatorInner>,
    config: &VdoSignalingConfig,
) -> Result<WebRtcPeerConfig, EmumbleError> {
    config.validate()?;
    let _guard = inner.peer_cfg_lock.lock().await;
    if let Some((cached_cfg, peer_cfg, cached_at)) = inner
        .state
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .peer_cfg_cache
        .clone()
        && &cached_cfg == config
        && cached_at.elapsed() < peer_cfg_ttl(&cached_cfg, &peer_cfg, inner.turn_discovery_enabled)
    {
        return Ok(peer_cfg);
    }
    let peer_cfg =
        WebRtcPeerConfig::from_signaling_config(config, inner.turn_discovery_enabled, 0, false)
            .await;
    let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
    guard.peer_cfg = Some(peer_cfg.clone());
    guard.peer_cfg_cache = Some((config.clone(), peer_cfg.clone(), std::time::Instant::now()));
    Ok(peer_cfg)
}

pub(super) async fn connect_and_join(
    config: &VdoSignalingConfig,
    room: Option<(&VdoRoomId, &PasswordMode)>,
) -> Result<
    (
        SignalingClient,
        broadcast::Receiver<SignalingEvent>,
        Vec<SignalingEvent>,
    ),
    VdoError,
> {
    let (client, mut rx) = SignalingClient::connect(
        config.signaling_url.clone(),
        Duration::from_millis(config.connect_timeout_ms),
        ReconnectPolicy::default(),
    )
    .await?;
    let mut early_events = Vec::new();
    if let Some((room_id, password_mode)) = room {
        let hashed_room = hash_room_for_mode(room_id.as_str(), password_mode, DEFAULT_SALT);
        if let Err(err) = client.join_room(hashed_room, false, None) {
            client.disconnect().await;
            return Err(err);
        }
        let deadline = tokio::time::Instant::now() + JOIN_ACK_TIMEOUT;
        while tokio::time::Instant::now() < deadline {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            match tokio::time::timeout(remaining, rx.recv()).await {
                Ok(Ok(SignalingEvent::Message(msg @ InboundSignalMessage::Listing { .. }))) => {
                    early_events.push(SignalingEvent::Message(msg));
                    break;
                }
                Ok(Ok(SignalingEvent::Message(msg @ InboundSignalMessage::JoinRoom { .. }))) => {
                    early_events.push(SignalingEvent::Message(msg));
                    break;
                }
                Ok(Ok(SignalingEvent::Disconnected { reason })) => {
                    client.disconnect().await;
                    return Err(VdoError::Validation(format!(
                        "signaling disconnected while joining room: {reason}"
                    )));
                }
                Ok(Ok(other)) => early_events.push(other),
                Ok(Err(broadcast::error::RecvError::Lagged(_))) => continue,
                Ok(Err(broadcast::error::RecvError::Closed)) => {
                    client.disconnect().await;
                    return Err(VdoError::Validation(
                        "signaling closed while joining room".to_owned(),
                    ));
                }
                Err(_) => break,
            }
        }
    }
    Ok((client, rx, early_events))
}

impl LiveVdoCoordinator {
    pub fn join_room_with_options(
        &self,
        config: VdoSignalingConfig,
        room_id: VdoRoomId,
        password_mode: PasswordMode,
    ) -> crate::traits::BoxFuture<'_, Result<(), EmumbleError>> {
        let inner = Arc::clone(&self.inner);
        Box::pin(async move {
            let peer_cfg = ensure_peer_config(&inner, &config).await?;
            let (prev_sig, prev_task) = {
                let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
                let prev_sig = guard.signaling.take();
                let prev_task = inner
                    .signal_task
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .take();
                guard.room_signaling_state = VdoSignalingState::Connecting;
                (prev_sig, prev_task)
            };
            inner.recompute_signaling_state();
            if let Some(sig) = prev_sig {
                sig.disconnect().await;
            }
            if let Some(task) = prev_task {
                task.abort();
            }

            let session_gen = inner.session_gen.fetch_add(1, Ordering::AcqRel) + 1;
            let (client, rx, _early) =
                match connect_and_join(&config, Some((&room_id, &password_mode))).await {
                    Ok(res) => res,
                    Err(err) => {
                        inner
                            .state
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .room_signaling_state = VdoSignalingState::Disconnected;
                        inner.recompute_signaling_state();
                        return Err(err.into());
                    }
                };
            if inner.session_gen.load(Ordering::Acquire) != session_gen {
                client.disconnect().await;
                return Ok(());
            }
            let handle = spawn_signaling_event_loop(Arc::clone(&inner), rx, session_gen);
            let stale_handle = {
                let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
                if guard.tearing_down || inner.session_gen.load(Ordering::Acquire) != session_gen {
                    Some(handle)
                } else {
                    guard.room_signaling_state = VdoSignalingState::Connected;
                    guard.signaling = Some(client.clone());
                    guard.config = Some(config);
                    guard.peer_cfg = Some(peer_cfg);
                    guard.room_id = Some(room_id);
                    guard.room_password_mode = password_mode;
                    *inner.signal_task.lock().unwrap_or_else(|e| e.into_inner()) = Some(handle);
                    None
                }
            };
            if let Some(handle) = stale_handle {
                handle.abort();
                client.disconnect().await;
                return Ok(());
            }
            inner.recompute_signaling_state();
            Ok(())
        })
    }
}
