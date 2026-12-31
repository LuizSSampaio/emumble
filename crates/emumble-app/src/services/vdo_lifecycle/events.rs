//! Mumble and VDO.ninja event hooks and stream audio controls on [`VdoChannelLifecycle`].

use emumble_core::events::{
    MumbleServerConfig, MumbleServerSnapshot, MumbleUser, SanitizedTextMessage,
};
use emumble_media::SystemAudioCapture;
use emumble_vdo::{VdoCoordinator, VdoSignalingState};

use super::VdoChannelLifecycle;

impl VdoChannelLifecycle {
    pub fn set_stream_gain_millis(&self, stream_id: &str, gain_millis: u16) {
        let is_local = {
            let guard = self.lifecycle.lock().unwrap_or_else(|e| e.into_inner());
            guard
                .local_share()
                .is_some_and(|share| share.stream_id == stream_id)
        };
        if is_local {
            let gain = (f32::from(gain_millis) / 1_000.0).clamp(0.0, 2.0);
            let _ = self.live_media.set_gain(gain);
        } else {
            self.vdo_audio
                .set_stream_gain_millis(stream_id, gain_millis);
        }
        let actions = self
            .lifecycle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .set_stream_gain_millis(stream_id, gain_millis);
        self.emit_sync_actions(actions);
    }

    pub fn set_stream_muted(&self, stream_id: &str, muted: bool) {
        let is_local = {
            let guard = self.lifecycle.lock().unwrap_or_else(|e| e.into_inner());
            guard
                .local_share()
                .is_some_and(|share| share.stream_id == stream_id)
        };
        if is_local {
            self.live_media.set_muted(muted);
        } else {
            self.vdo_audio.set_stream_muted(stream_id, muted);
        }
        let actions = self
            .lifecycle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .set_stream_muted(stream_id, muted);
        self.emit_sync_actions(actions);
    }

    pub fn on_server_snapshot(&self, snapshot: &MumbleServerSnapshot) {
        let actions = self
            .lifecycle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .apply_snapshot(snapshot);
        self.emit_sync_actions(actions);
    }

    pub fn on_server_config_updated(&self, config: &MumbleServerConfig) {
        self.lifecycle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .set_server_config(config.clone());
    }

    pub async fn on_text_message(&self, msg: &SanitizedTextMessage) {
        let actions = self
            .lifecycle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .handle_text_message(msg);
        self.execute_actions(actions).await;
    }

    pub async fn on_user_updated(&self, user: &MumbleUser) {
        let switched_channel = {
            let guard = self.lifecycle.lock().unwrap_or_else(|e| e.into_inner());
            guard.own_session() == Some(user.session)
                && guard
                    .active_channel_id()
                    .is_some_and(|ch| ch != user.channel_id)
        };
        if switched_channel {
            self.invalidate_share_generation();
        }
        let actions = self
            .lifecycle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .handle_user_updated(user);
        self.execute_actions(actions).await;
    }

    pub async fn on_user_removed(&self, session: u32) {
        let actions = self
            .lifecycle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .handle_user_removed(session);
        self.execute_actions(actions).await;
    }

    pub async fn on_peer_closed(&self, stream_id: &str) {
        let actions = self
            .lifecycle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .handle_peer_closed(stream_id);
        if !actions.is_empty() {
            self.vdo_media.cleanup_stream(stream_id);
            self.vdo_audio.remove_stream(stream_id);
        }
        self.execute_actions(actions).await;
    }

    pub async fn on_password_failed(&self, stream_id: &str) {
        self.vdo_media.cleanup_stream(stream_id);
        self.vdo_audio.remove_stream(stream_id);
        let actions = self
            .lifecycle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .handle_password_failed(stream_id);
        self.execute_actions(actions).await;
    }

    pub async fn on_mumble_disconnected(&self) {
        self.invalidate_share_generation();
        let _op_guard = self.share_op_lock.lock().await;
        self.vdo_media.stop_outbound();
        self.vdo_media.clear_all_streams();
        self.vdo_audio.stop_outbound(&self.live_media);
        self.vdo_audio.clear_all_streams();
        let actions = self
            .lifecycle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .handle_mumble_disconnected();
        self.execute_actions(actions).await;
        *self.active_room.lock().unwrap_or_else(|e| e.into_inner()) = None;
        if self.live_vdo.signaling_state() != VdoSignalingState::Disconnected {
            let _ = self.live_vdo.disconnect().await;
        }
    }

    pub async fn shutdown(&self) {
        self.on_mumble_disconnected().await;
        let _ = self.live_media.stop_all();
    }
}
