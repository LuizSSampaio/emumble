//! Stream subscription and unsubscription methods for [`VdoChannelLifecycle`].

use emumble_core::EmumbleError;
use emumble_core::events::VdoSubscribeArgsDto;
use emumble_vdo::discovery::coordinator::SubscribeResolution;
use emumble_vdo::{VdoCoordinator, VdoSubscribeRequest};

use super::VdoChannelLifecycle;
use super::actions::default_channel_room;

impl VdoChannelLifecycle {
    /// Subscribes to a discovered remote stream, prompting for password if locked.
    pub async fn subscribe_stream(&self, dto: VdoSubscribeArgsDto) -> Result<(), EmumbleError> {
        dto.validate()?;
        emumble_media::validate_non_empty_id("stream_id", &dto.stream_id)?;

        let (resolution, actions) = self
            .lifecycle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .request_subscribe(&dto.stream_id, dto.password.as_deref(), dto.no_password)?;
        self.execute_actions(actions).await;

        let SubscribeResolution::Ready {
            stream_id,
            room_id,
            password_mode,
        } = resolution
        else {
            return Ok(());
        };

        let resolved_room = match room_id {
            Some(r) => r,
            None => {
                let ch = dto
                    .channel_id
                    .or_else(|| {
                        self.lifecycle
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .active_channel_id()
                    })
                    .unwrap_or(0);
                default_channel_room(ch)?
            }
        };
        self.ensure_joined_room(&resolved_room).await?;
        let req = VdoSubscribeRequest {
            room_id: resolved_room,
            stream_id: stream_id.clone(),
            password: dto.password,
        };
        self.live_vdo
            .subscribe_with_options(req, password_mode)
            .await?;

        let post_actions = self
            .lifecycle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .mark_subscribed(&stream_id, true);
        self.execute_actions(post_actions).await;
        Ok(())
    }

    /// Unsubscribes from `stream_id` and cleans up its decoder, frame buffer, and audio track.
    pub async fn unsubscribe_stream(&self, stream_id: &str) -> Result<(), EmumbleError> {
        emumble_media::validate_non_empty_id("stream_id", stream_id)?;
        self.vdo_media.cleanup_stream(stream_id);
        self.vdo_audio.remove_stream(stream_id);
        let actions = self
            .lifecycle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .mark_subscribed(stream_id, false);
        self.execute_actions(actions).await;
        let _ = self.live_vdo.unsubscribe(stream_id.to_owned()).await;
        Ok(())
    }
}
