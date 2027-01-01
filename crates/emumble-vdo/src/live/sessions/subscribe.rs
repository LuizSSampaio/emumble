//! Dedicated per-subscriber WebSocket signaling startup.

use std::sync::Arc;

use emumble_core::error::EmumbleError;

use super::{connect_and_join, ensure_peer_config};
use crate::live::VdoCoordinatorEvent;
use crate::live::coordinator::LiveVdoCoordinator;
use crate::live::observers::build_sub_observer;
use crate::live::peer_handlers::spawn_subscriber_signal_loop;
use crate::live::state::{SubEntry, remove_mapping_if_eq};
use crate::protocol::crypto::hash_stream_id_for_mode;
use crate::protocol::sanitize::{DEFAULT_SALT, PasswordMode};
use crate::traits::{
    BoxFuture, VdoError, VdoRole, VdoRoomId, VdoSignalingConfig, VdoSignalingState, VdoStreamInfo,
    VdoStreamState, VdoSubscribeRequest,
};
use crate::webrtc::{ViewerSession, ViewerSessionArgs};

impl LiveVdoCoordinator {
    pub fn subscribe_with_options(
        &self,
        request: VdoSubscribeRequest,
        password_mode: PasswordMode,
    ) -> BoxFuture<'_, Result<(), EmumbleError>> {
        let inner = Arc::clone(&self.inner);
        Box::pin(async move {
            let config = {
                let guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
                guard.config.clone().ok_or_else(|| VdoError::InvalidState {
                    operation: "subscribe",
                    state: guard.signaling_state,
                })?
            };
            let join_room = Some(request.room_id.clone());
            subscribe_inner(inner, config, request, join_room, password_mode, None)
                .await
                .map(|_| ())
        })
    }

    pub fn subscribe_with_config(
        &self,
        config: VdoSignalingConfig,
        request: VdoSubscribeRequest,
        join_room: Option<VdoRoomId>,
        password_mode: PasswordMode,
    ) -> BoxFuture<'_, Result<(), EmumbleError>> {
        let inner = Arc::clone(&self.inner);
        Box::pin(async move {
            subscribe_inner(inner, config, request, join_room, password_mode, None)
                .await
                .map(|_| ())
        })
    }

    pub fn subscribe_with_config_gen(
        &self,
        config: VdoSignalingConfig,
        request: VdoSubscribeRequest,
        join_room: Option<VdoRoomId>,
        password_mode: PasswordMode,
        watch_gen: Option<u64>,
    ) -> BoxFuture<'_, Result<u64, EmumbleError>> {
        let inner = Arc::clone(&self.inner);
        Box::pin(subscribe_inner(
            inner,
            config,
            request,
            join_room,
            password_mode,
            watch_gen,
        ))
    }

    pub fn unsubscribe_if_gen(
        &self,
        stream_id: String,
        expected_gen: u64,
    ) -> BoxFuture<'_, Result<(), EmumbleError>> {
        let inner = Arc::clone(&self.inner);
        Box::pin(async move {
            crate::live::state::unsubscribe_with_reason_if_gen(
                &inner,
                &stream_id,
                "unsubscribed".to_owned(),
                Some(expected_gen),
            )
            .await
        })
    }
}

async fn subscribe_inner(
    inner: Arc<crate::live::state::CoordinatorInner>,
    config: VdoSignalingConfig,
    request: VdoSubscribeRequest,
    join_room: Option<VdoRoomId>,
    password_mode: PasswordMode,
    watch_gen: Option<u64>,
) -> Result<u64, EmumbleError> {
    use std::sync::atomic::Ordering;

    request.validate()?;
    let hashed_sid = hash_stream_id_for_mode(&request.stream_id, &password_mode, DEFAULT_SALT);
    let teardown_gen = inner.teardown_gen.load(Ordering::Acquire);
    let peer_cfg = ensure_peer_config(&inner, &config).await?;

    let (mut prev_entry, generation) = {
        let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        if guard.tearing_down || inner.teardown_gen.load(Ordering::Acquire) != teardown_gen {
            return Err(VdoError::InvalidState {
                operation: "subscribe",
                state: VdoSignalingState::Disconnected,
            }
            .into());
        }
        let generation = inner.next_generation(&mut guard);
        guard
            .pending_sub_gens
            .insert(request.stream_id.clone(), generation);
        let prev = guard.subscribers.remove(&request.stream_id);
        if let Some(ref p) = prev {
            remove_mapping_if_eq(
                &mut guard.hashed_to_raw_sub,
                &p.session.hashed_stream_id,
                &request.stream_id,
            );
        }
        guard.pending_retry_subs.remove(&request.stream_id);
        (prev, generation)
    };
    if let Some(mut prev) = prev_entry.take() {
        if let Some(task) = prev.signal_task.take() {
            task.abort();
        }
        prev.signaling.stop_play(&prev.session.hashed_stream_id);
        prev.session.close().await;
        prev.signaling.disconnect().await;
    }

    let room_ref = join_room.as_ref().map(|r| (r, &password_mode));
    let (signaling, rx, early_events) = connect_and_join(&config, room_ref).await?;

    let session = Arc::new(ViewerSession::new(ViewerSessionArgs {
        raw_stream_id: request.stream_id.clone(),
        hashed_stream_id: hashed_sid.clone(),
        password_mode: password_mode.clone(),
        generation,
        peer_cfg,
        signaling: signaling.clone(),
        observer: build_sub_observer(&inner, generation),
    }));
    let info = VdoStreamInfo {
        stream_id: request.stream_id.clone(),
        room_id: request.room_id,
        label: request.stream_id.clone(),
        peer_id: None,
        publisher_name: None,
        role: VdoRole::Subscribe,
        state: VdoStreamState::Negotiating,
        channel_id: None,
        has_audio: false,
        password_protected: matches!(password_mode, PasswordMode::Custom(_)),
        video_codec: None,
        width: None,
        height: None,
        generation: watch_gen,
    };
    let (rejected, displaced) = {
        let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let owns_reservation = !guard.tearing_down
            && inner.teardown_gen.load(Ordering::Acquire) == teardown_gen
            && guard.pending_sub_gens.get(&request.stream_id) == Some(&generation);
        if !owns_reservation {
            if guard.pending_sub_gens.get(&request.stream_id) == Some(&generation) {
                guard.pending_sub_gens.remove(&request.stream_id);
            }
            (true, None)
        } else {
            guard.pending_sub_gens.remove(&request.stream_id);
            guard.config.get_or_insert(config);
            let displaced = guard.subscribers.insert(
                request.stream_id.clone(),
                SubEntry {
                    session: Arc::clone(&session),
                    signaling: signaling.clone(),
                    signal_task: None,
                    signaling_state: VdoSignalingState::Connected,
                },
            );
            guard
                .hashed_to_raw_sub
                .insert(hashed_sid.clone(), request.stream_id.clone());
            guard
                .sub_stream_infos
                .insert(request.stream_id.clone(), info.clone());
            (false, displaced)
        }
    };
    if let Some(mut old) = displaced {
        if let Some(task) = old.signal_task.take() {
            task.abort();
        }
        old.signaling.stop_play(&old.session.hashed_stream_id);
        old.session.close().await;
        old.signaling.disconnect().await;
    }
    if rejected {
        signaling.disconnect().await;
        return Err(VdoError::InvalidState {
            operation: "subscribe",
            state: VdoSignalingState::Disconnected,
        }
        .into());
    }
    if let Err(err) = signaling.play_stream(hashed_sid) {
        let _ = crate::live::state::unsubscribe_with_reason_if_gen(
            &inner,
            &request.stream_id,
            "play failed".to_owned(),
            Some(generation),
        )
        .await;
        return Err(err.into());
    }
    let still_current = {
        let guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .subscribers
            .get(&request.stream_id)
            .is_some_and(|entry| entry.session.generation == generation)
    };
    if still_current {
        let signal_task = spawn_subscriber_signal_loop(
            Arc::clone(&inner),
            Arc::clone(&session),
            signaling.clone(),
            early_events,
            rx,
            generation,
        );
        let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = guard.subscribers.get_mut(&request.stream_id)
            && entry.session.generation == generation
        {
            entry.signal_task = Some(signal_task);
        } else {
            signal_task.abort();
        }
    }
    inner.recompute_signaling_state();
    inner.emit(VdoCoordinatorEvent::StreamUpdated(info));
    Ok(generation)
}
