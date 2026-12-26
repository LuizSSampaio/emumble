//! Room join, publish, and subscribe session startup on [`LiveVdoCoordinator`].

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use emumble_core::error::EmumbleError;

use super::VdoCoordinatorEvent;
use super::coordinator::LiveVdoCoordinator;
use super::observers::{build_pub_observer, build_sub_observer};
use super::peer_handlers::spawn_signaling_event_loop;
use super::state::teardown_all;
use crate::protocol::crypto::{hash_room_for_mode, hash_stream_id_for_mode};
use crate::protocol::sanitize::{DEFAULT_SALT, PasswordMode};
use crate::signaling::{ReconnectPolicy, SignalingClient};
use crate::traits::{
    BoxFuture, VdoError, VdoPublishRequest, VdoRole, VdoRoomId, VdoSignalingConfig,
    VdoSignalingState, VdoStreamInfo, VdoStreamState, VdoSubscribeRequest, VdoVideoCodec,
};
use crate::webrtc::config::WebRtcPeerConfig;
use crate::webrtc::{PublisherSession, PublisherSessionArgs, ViewerSession, ViewerSessionArgs};

impl LiveVdoCoordinator {
    pub fn join_room_with_options(
        &self,
        config: VdoSignalingConfig,
        room_id: VdoRoomId,
        password_mode: PasswordMode,
    ) -> BoxFuture<'_, Result<(), EmumbleError>> {
        let inner = Arc::clone(&self.inner);
        Box::pin(async move {
            config.validate()?;
            let prev_client = inner
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .signaling
                .is_some();
            if prev_client {
                teardown_all(&inner).await;
            }

            let session_gen = inner.session_gen.fetch_add(1, Ordering::AcqRel) + 1;
            inner
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .signaling_state = VdoSignalingState::Connecting;
            inner.emit(VdoCoordinatorEvent::SignalingStateChanged(
                VdoSignalingState::Connecting,
            ));

            let peer_cfg = WebRtcPeerConfig::from_signaling_config(
                &config,
                inner.turn_discovery_enabled,
                0,
                false,
            )
            .await;

            let (client, rx) = match SignalingClient::connect(
                config.signaling_url.clone(),
                Duration::from_millis(config.connect_timeout_ms),
                ReconnectPolicy::default(),
            )
            .await
            {
                Ok(res) => res,
                Err(err) => {
                    inner
                        .state
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .signaling_state = VdoSignalingState::Disconnected;
                    inner.emit(VdoCoordinatorEvent::SignalingStateChanged(
                        VdoSignalingState::Disconnected,
                    ));
                    return Err(err.into());
                }
            };

            let hashed_room = hash_room_for_mode(room_id.as_str(), &password_mode, DEFAULT_SALT);
            client.join_room(hashed_room, false, None)?;
            let handle = spawn_signaling_event_loop(Arc::clone(&inner), rx, session_gen);
            {
                let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
                guard.signaling_state = VdoSignalingState::Connected;
                guard.signaling = Some(client);
                guard.config = Some(config);
                guard.peer_cfg = Some(peer_cfg);
                guard.room_id = Some(room_id);
                guard.room_password_mode = password_mode;
                *inner.signal_task.lock().unwrap_or_else(|e| e.into_inner()) = Some(handle);
            }
            inner.emit(VdoCoordinatorEvent::SignalingStateChanged(
                VdoSignalingState::Connected,
            ));
            Ok(())
        })
    }

    pub fn start_publish_with_options(
        &self,
        request: VdoPublishRequest,
        password_mode: PasswordMode,
    ) -> BoxFuture<'_, Result<VdoStreamInfo, EmumbleError>> {
        let inner = Arc::clone(&self.inner);
        Box::pin(async move {
            request.validate()?;
            let codec = request.preferred_codec.unwrap_or(VdoVideoCodec::H264);
            let hashed_sid =
                hash_stream_id_for_mode(&request.stream_id, &password_mode, DEFAULT_SALT);
            let (signaling, peer_cfg, generation, prev_pub) = {
                let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
                let signaling = guard
                    .signaling
                    .clone()
                    .ok_or_else(|| VdoError::InvalidState {
                        operation: "start_publish",
                        state: guard.signaling_state,
                    })?;
                let peer_cfg = guard
                    .peer_cfg
                    .clone()
                    .ok_or_else(|| VdoError::InvalidState {
                        operation: "start_publish",
                        state: guard.signaling_state,
                    })?;
                let generation = inner.next_generation(&mut guard);
                let prev = guard.publishers.remove(&request.stream_id);
                if let Some(ref p) = prev {
                    remove_stale_mapping(
                        &mut guard.hashed_to_raw_pub,
                        &p.hashed_stream_id,
                        &request.stream_id,
                    );
                }
                (signaling, peer_cfg, generation, prev)
            };
            if let Some(prev) = prev_pub {
                signaling.stop_seed(&prev.hashed_stream_id);
                prev.close_all().await;
            }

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
            };
            {
                let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
                guard.publishers.insert(request.stream_id.clone(), session);
                guard
                    .hashed_to_raw_pub
                    .insert(hashed_sid.clone(), request.stream_id.clone());
                guard
                    .stream_infos
                    .insert(request.stream_id.clone(), info.clone());
            }
            signaling.seed_stream(hashed_sid)?;
            inner.emit(VdoCoordinatorEvent::StreamUpdated(info.clone()));
            Ok(info)
        })
    }

    pub fn subscribe_with_options(
        &self,
        request: VdoSubscribeRequest,
        password_mode: PasswordMode,
    ) -> BoxFuture<'_, Result<(), EmumbleError>> {
        let inner = Arc::clone(&self.inner);
        Box::pin(async move {
            request.validate()?;
            let hashed_sid =
                hash_stream_id_for_mode(&request.stream_id, &password_mode, DEFAULT_SALT);
            let (signaling, peer_cfg, generation, prev_sub) = {
                let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
                let signaling = guard
                    .signaling
                    .clone()
                    .ok_or_else(|| VdoError::InvalidState {
                        operation: "subscribe",
                        state: guard.signaling_state,
                    })?;
                let peer_cfg = guard
                    .peer_cfg
                    .clone()
                    .ok_or_else(|| VdoError::InvalidState {
                        operation: "subscribe",
                        state: guard.signaling_state,
                    })?;
                let generation = inner.next_generation(&mut guard);
                let prev = guard.subscribers.remove(&request.stream_id);
                if let Some(ref p) = prev {
                    remove_stale_mapping(
                        &mut guard.hashed_to_raw_sub,
                        &p.hashed_stream_id,
                        &request.stream_id,
                    );
                }
                guard.pending_retry_subs.remove(&request.stream_id);
                (signaling, peer_cfg, generation, prev)
            };
            if let Some(prev) = prev_sub {
                signaling.stop_play(&prev.hashed_stream_id);
                prev.close().await;
            }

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
            };
            {
                let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
                guard.subscribers.insert(request.stream_id.clone(), session);
                guard
                    .hashed_to_raw_sub
                    .insert(hashed_sid.clone(), request.stream_id.clone());
                guard
                    .stream_infos
                    .insert(request.stream_id.clone(), info.clone());
            }
            signaling.play_stream(hashed_sid)?;
            inner.emit(VdoCoordinatorEvent::StreamUpdated(info));
            Ok(())
        })
    }
}

fn remove_stale_mapping(map: &mut HashMap<String, String>, hashed_sid: &str, raw_sid: &str) {
    if map.get(hashed_sid).is_some_and(|raw| raw == raw_sid) {
        map.remove(hashed_sid);
    }
}
