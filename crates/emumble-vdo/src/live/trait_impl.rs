//! [`VdoCoordinator`] trait implementation for [`LiveVdoCoordinator`].

use std::sync::Arc;

use emumble_core::error::EmumbleError;

use super::coordinator::LiveVdoCoordinator;
use super::state::{stop_publish_inner, teardown_all, unsubscribe_inner};
use crate::protocol::sanitize::PasswordMode;
use crate::traits::{
    BoxFuture, StreamAnnouncement, VdoCoordinator, VdoError, VdoPublishRequest, VdoRoomId,
    VdoSignalingConfig, VdoSignalingState, VdoStreamInfo, VdoStreamState, VdoSubscribeRequest,
    WebRtcMetrics,
};

impl VdoCoordinator for LiveVdoCoordinator {
    fn start_publish(
        &self,
        stream_id: String,
        label: String,
    ) -> BoxFuture<'_, Result<StreamAnnouncement, EmumbleError>> {
        Box::pin(async move {
            let room_id = {
                let guard = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
                guard
                    .room_id
                    .clone()
                    .ok_or_else(|| VdoError::InvalidState {
                        operation: "start_publish",
                        state: guard.signaling_state,
                    })?
            };
            let req = VdoPublishRequest {
                room_id,
                stream_id,
                label,
                channel_id: None,
                has_audio: true,
                password: None,
                preferred_codec: None,
            };
            let info = self
                .start_publish_with_options(req, PasswordMode::Default)
                .await?;
            Ok(StreamAnnouncement::from_stream_info(
                &info,
                info.channel_id.unwrap_or(0),
            ))
        })
    }

    fn stop_publish(&self, stream_id: String) -> BoxFuture<'_, Result<(), EmumbleError>> {
        let inner = Arc::clone(&self.inner);
        Box::pin(async move { stop_publish_inner(&inner, &stream_id).await })
    }

    fn subscribe(
        &self,
        stream_id: String,
        password: Option<String>,
    ) -> BoxFuture<'_, Result<(), EmumbleError>> {
        Box::pin(async move {
            let room_id = {
                let guard = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
                guard
                    .room_id
                    .clone()
                    .ok_or_else(|| VdoError::InvalidState {
                        operation: "subscribe",
                        state: guard.signaling_state,
                    })?
            };
            let mode = PasswordMode::from_parts(password.as_deref(), false)?;
            let req = VdoSubscribeRequest {
                room_id,
                stream_id,
                password,
            };
            self.subscribe_with_options(req, mode).await
        })
    }

    fn metrics(&self, stream_id: &str) -> Option<WebRtcMetrics> {
        let guard = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .pub_metrics
            .get(stream_id)
            .or_else(|| guard.sub_metrics.get(stream_id))
            .cloned()
    }

    fn signaling_state(&self) -> VdoSignalingState {
        self.inner
            .state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .signaling_state
    }

    fn active_streams(&self) -> Vec<VdoStreamInfo> {
        let guard = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .pub_stream_infos
            .values()
            .chain(guard.sub_stream_infos.values())
            .filter(|s| !matches!(s.state, VdoStreamState::Stopped))
            .cloned()
            .collect()
    }

    fn join_room(
        &self,
        config: VdoSignalingConfig,
        room_id: VdoRoomId,
    ) -> BoxFuture<'_, Result<(), EmumbleError>> {
        self.join_room_with_options(config, room_id, PasswordMode::Default)
    }

    fn leave_room(&self, room_id: VdoRoomId) -> BoxFuture<'_, Result<(), EmumbleError>> {
        let inner = Arc::clone(&self.inner);
        Box::pin(async move {
            let (pub_ids, sub_ids) = {
                let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
                if guard.room_id.as_ref() == Some(&room_id) {
                    guard.room_id = None;
                }
                if let Some(sig) = guard.signaling.as_ref() {
                    sig.clear_room_intent();
                }
                let pubs: Vec<String> = guard
                    .pub_stream_infos
                    .values()
                    .filter(|s| s.room_id == room_id)
                    .map(|s| s.stream_id.clone())
                    .collect();
                let subs: Vec<String> = guard
                    .sub_stream_infos
                    .values()
                    .filter(|s| s.room_id == room_id)
                    .map(|s| s.stream_id.clone())
                    .collect();
                (pubs, subs)
            };
            for sid in pub_ids {
                let _ = stop_publish_inner(&inner, &sid).await;
            }
            for sid in sub_ids {
                let _ = unsubscribe_inner(&inner, &sid).await;
            }
            Ok(())
        })
    }

    fn start_publish_request(
        &self,
        request: VdoPublishRequest,
    ) -> BoxFuture<'_, Result<VdoStreamInfo, EmumbleError>> {
        let mode = match PasswordMode::from_parts(request.password.as_deref(), false) {
            Ok(m) => m,
            Err(err) => return Box::pin(async move { Err(err) }),
        };
        self.start_publish_with_options(request, mode)
    }

    fn subscribe_request(
        &self,
        request: VdoSubscribeRequest,
    ) -> BoxFuture<'_, Result<(), EmumbleError>> {
        let mode = match PasswordMode::from_parts(request.password.as_deref(), false) {
            Ok(m) => m,
            Err(err) => return Box::pin(async move { Err(err) }),
        };
        self.subscribe_with_options(request, mode)
    }

    fn unsubscribe(&self, stream_id: String) -> BoxFuture<'_, Result<(), EmumbleError>> {
        let inner = Arc::clone(&self.inner);
        Box::pin(async move { unsubscribe_inner(&inner, &stream_id).await })
    }

    fn disconnect(&self) -> BoxFuture<'_, Result<(), EmumbleError>> {
        let inner = Arc::clone(&self.inner);
        Box::pin(async move {
            teardown_all(&inner).await;
            Ok(())
        })
    }
}
