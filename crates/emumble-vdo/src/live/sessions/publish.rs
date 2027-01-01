//! Dedicated per-publisher WebSocket signaling startup.

use std::sync::Arc;

use emumble_core::error::EmumbleError;

use super::{connect_and_join, ensure_peer_config};
use crate::live::VdoCoordinatorEvent;
use crate::live::coordinator::LiveVdoCoordinator;
use crate::live::observers::build_pub_observer;
use crate::live::peer_handlers::spawn_publisher_signal_loop;
use crate::live::state::{PubEntry, remove_mapping_if_eq};
use crate::protocol::crypto::hash_stream_id_for_mode;
use crate::protocol::sanitize::{DEFAULT_SALT, PasswordMode};
use crate::traits::{
    BoxFuture, VdoError, VdoPublishRequest, VdoRole, VdoSignalingConfig, VdoSignalingState,
    VdoStreamInfo, VdoStreamState, VdoVideoCodec,
};
use crate::webrtc::{PublisherSession, PublisherSessionArgs};

impl LiveVdoCoordinator {
    pub fn start_publish_with_options(
        &self,
        request: VdoPublishRequest,
        password_mode: PasswordMode,
    ) -> BoxFuture<'_, Result<VdoStreamInfo, EmumbleError>> {
        let inner = Arc::clone(&self.inner);
        Box::pin(async move {
            let config = {
                let guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
                guard.config.clone().ok_or_else(|| VdoError::InvalidState {
                    operation: "start_publish",
                    state: guard.signaling_state,
                })?
            };
            start_publish_inner(inner, config, request, password_mode).await
        })
    }

    pub fn start_publish_with_config(
        &self,
        config: VdoSignalingConfig,
        request: VdoPublishRequest,
        password_mode: PasswordMode,
    ) -> BoxFuture<'_, Result<VdoStreamInfo, EmumbleError>> {
        let inner = Arc::clone(&self.inner);
        Box::pin(start_publish_inner(inner, config, request, password_mode))
    }
}

async fn start_publish_inner(
    inner: Arc<crate::live::state::CoordinatorInner>,
    config: VdoSignalingConfig,
    request: VdoPublishRequest,
    password_mode: PasswordMode,
) -> Result<VdoStreamInfo, EmumbleError> {
    use std::sync::atomic::Ordering;

    request.validate()?;
    let codec = request.preferred_codec.unwrap_or(VdoVideoCodec::H264);
    let hashed_sid = hash_stream_id_for_mode(&request.stream_id, &password_mode, DEFAULT_SALT);
    let teardown_gen = inner.teardown_gen.load(Ordering::Acquire);
    let peer_cfg = ensure_peer_config(&inner, &config).await?;

    let (mut prev_entry, generation) = {
        let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        if guard.tearing_down || inner.teardown_gen.load(Ordering::Acquire) != teardown_gen {
            return Err(VdoError::InvalidState {
                operation: "start_publish",
                state: VdoSignalingState::Disconnected,
            }
            .into());
        }
        let generation = inner.next_generation(&mut guard);
        guard
            .pending_pub_gens
            .insert(request.stream_id.clone(), generation);
        let prev = guard.publishers.remove(&request.stream_id);
        if let Some(ref p) = prev {
            remove_mapping_if_eq(
                &mut guard.hashed_to_raw_pub,
                &p.session.hashed_stream_id,
                &request.stream_id,
            );
        }
        (prev, generation)
    };
    if let Some(mut prev) = prev_entry.take() {
        if let Some(task) = prev.signal_task.take() {
            task.abort();
        }
        prev.signaling.stop_seed(&prev.session.hashed_stream_id);
        prev.session.close_all().await;
        prev.signaling.disconnect().await;
    }

    let (signaling, rx, early_events) =
        connect_and_join(&config, Some((&request.room_id, &password_mode))).await?;

    let session = Arc::new(PublisherSession::new(PublisherSessionArgs {
        raw_stream_id: request.stream_id.clone(),
        hashed_stream_id: hashed_sid.clone(),
        video_codec: codec,
        has_audio: request.has_audio,
        password_mode: password_mode.clone(),
        generation,
        peer_cfg,
        signaling: signaling.clone(),
        observer: build_pub_observer(&inner, generation),
    }));
    let info = VdoStreamInfo {
        stream_id: request.stream_id.clone(),
        room_id: request.room_id,
        label: request.label,
        peer_id: None,
        publisher_name: None,
        role: VdoRole::Publish,
        state: VdoStreamState::Announced,
        channel_id: request.channel_id,
        has_audio: request.has_audio,
        password_protected: matches!(password_mode, PasswordMode::Custom(_)),
        video_codec: Some(codec),
        width: None,
        height: None,
        generation: Some(generation),
    };
    let (rejected, displaced) = {
        let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let owns_reservation = !guard.tearing_down
            && inner.teardown_gen.load(Ordering::Acquire) == teardown_gen
            && guard.pending_pub_gens.get(&request.stream_id) == Some(&generation);
        if !owns_reservation {
            if guard.pending_pub_gens.get(&request.stream_id) == Some(&generation) {
                guard.pending_pub_gens.remove(&request.stream_id);
            }
            (true, None)
        } else {
            guard.pending_pub_gens.remove(&request.stream_id);
            guard.config.get_or_insert(config);
            let displaced = guard.publishers.insert(
                request.stream_id.clone(),
                PubEntry {
                    session: Arc::clone(&session),
                    signaling: signaling.clone(),
                    signal_task: None,
                    signaling_state: VdoSignalingState::Connected,
                },
            );
            guard
                .hashed_to_raw_pub
                .insert(hashed_sid.clone(), request.stream_id.clone());
            guard
                .pub_stream_infos
                .insert(request.stream_id.clone(), info.clone());
            (false, displaced)
        }
    };
    if let Some(mut old) = displaced {
        if let Some(task) = old.signal_task.take() {
            task.abort();
        }
        old.signaling.stop_seed(&old.session.hashed_stream_id);
        old.session.close_all().await;
        old.signaling.disconnect().await;
    }
    if rejected {
        signaling.disconnect().await;
        return Err(VdoError::InvalidState {
            operation: "start_publish",
            state: VdoSignalingState::Disconnected,
        }
        .into());
    }
    if let Err(err) = signaling.seed_stream(hashed_sid) {
        let _ =
            crate::live::state::stop_publish_if_gen(&inner, &request.stream_id, Some(generation))
                .await;
        return Err(err.into());
    }
    let still_current = {
        let guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .publishers
            .get(&request.stream_id)
            .is_some_and(|entry| entry.session.generation == generation)
    };
    if still_current {
        let signal_task = spawn_publisher_signal_loop(
            Arc::clone(&inner),
            Arc::clone(&session),
            early_events,
            rx,
            generation,
        );
        let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = guard.publishers.get_mut(&request.stream_id)
            && entry.session.generation == generation
        {
            entry.signal_task = Some(signal_task);
        } else {
            signal_task.abort();
        }
    }
    inner.recompute_signaling_state();
    inner.emit(VdoCoordinatorEvent::StreamUpdated(info.clone()));
    Ok(info)
}
