//! Stream subscription and unsubscription methods for [`VdoChannelLifecycle`].

use emumble_core::EmumbleError;
use emumble_core::events::VdoSubscribeArgsDto;
use emumble_vdo::discovery::coordinator::SubscribeResolution;
use emumble_vdo::{VdoCoordinator, VdoSubscribeRequest};

use super::VdoChannelLifecycle;
use super::actions::default_channel_room;

impl VdoChannelLifecycle {
    fn bump_sub_generation(&self, stream_id: &str) -> u64 {
        let mut guard = self
            .sub_generations
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let next = guard.get(stream_id).copied().unwrap_or(0).saturating_add(1);
        guard.insert(stream_id.to_owned(), next);
        next
    }

    fn is_sub_gen_current(&self, stream_id: &str, gen_id: u64) -> bool {
        self.sub_generations
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(stream_id)
            .copied()
            == Some(gen_id)
    }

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

        let join_room = room_id.clone();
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
        let sig_cfg = self.signaling_config();
        let req = VdoSubscribeRequest {
            room_id: resolved_room,
            stream_id: stream_id.clone(),
            password: dto.password,
        };
        let sub_gen = self.bump_sub_generation(&stream_id);
        let coord_gen = self
            .live_vdo
            .subscribe_with_config_gen(sig_cfg, req, join_room, password_mode, dto.watch_gen)
            .await?;

        let post_actions = {
            let mut guard = self.lifecycle.lock().unwrap_or_else(|e| e.into_inner());
            if !self.is_sub_gen_current(&stream_id, sub_gen) {
                None
            } else {
                Some(guard.mark_subscribed(&stream_id, true))
            }
        };
        let Some(post_actions) = post_actions else {
            let _ = self.live_vdo.unsubscribe_if_gen(stream_id, coord_gen).await;
            return Ok(());
        };
        self.execute_actions(post_actions).await;
        Ok(())
    }

    /// Unsubscribes from `stream_id` and cleans up its decoder, frame buffer, and audio track.
    pub async fn unsubscribe_stream(&self, stream_id: &str) -> Result<(), EmumbleError> {
        emumble_media::validate_non_empty_id("stream_id", stream_id)?;
        let sub_gen = self.bump_sub_generation(stream_id);
        self.vdo_media.cleanup_stream(stream_id);
        self.vdo_audio.remove_stream(stream_id);
        let actions = self
            .lifecycle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .mark_subscribed(stream_id, false);
        self.execute_actions(actions).await;
        let _ = self.live_vdo.unsubscribe(stream_id.to_owned()).await;
        if self.is_sub_gen_current(stream_id, sub_gen) {
            self.vdo_media.cleanup_stream(stream_id);
            self.vdo_audio.remove_stream(stream_id);
        }
        Ok(())
    }
}
