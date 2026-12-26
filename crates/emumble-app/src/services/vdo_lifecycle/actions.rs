//! Signaling config resolution and lifecycle action execution for [`VdoChannelLifecycle`].

use emumble_core::config::{VdoPreset, VdoSettings};
use emumble_core::events::{
    AppEvent, ChatTarget, ConnectionPhase, NoticeLevel, VdoChannelStreamDto,
};
use emumble_mumble::MumbleClient;
use emumble_vdo::{LifecycleAction, VdoCoordinator, VdoIceServer, VdoRoomId, VdoSignalingConfig};

use super::VdoChannelLifecycle;

impl VdoChannelLifecycle {
    pub fn set_vdo_signaling_override(&self, config: Option<VdoSignalingConfig>) {
        *self
            .signaling_override
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = config;
    }

    pub fn set_vdo_settings_override(&self, settings: Option<VdoSettings>) {
        *self
            .settings_override
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = settings;
    }

    pub fn current_vdo_settings(&self) -> VdoSettings {
        if let Some(over) = self
            .settings_override
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            return over;
        }
        if let Some(store) = &self.config_store {
            return store
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .vdo_settings()
                .clone();
        }
        VdoSettings::default()
    }

    pub(super) fn signaling_config(&self) -> VdoSignalingConfig {
        if let Some(over) = self
            .signaling_override
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            return over;
        }
        let settings = self.current_vdo_settings();
        let mut ice_servers = Vec::new();
        if !settings.stun_servers.is_empty() {
            ice_servers.push(VdoIceServer {
                urls: settings.stun_servers,
                username: None,
                credential: None,
            });
        }
        for turn in settings.turn_servers {
            ice_servers.push(VdoIceServer {
                urls: vec![turn.url],
                username: turn.username,
                credential: turn.credential,
            });
        }
        VdoSignalingConfig {
            signaling_url: settings.signaling_url,
            ice_servers,
            connect_timeout_ms: 15_000,
        }
    }

    pub fn active_channel_streams(&self) -> Vec<VdoChannelStreamDto> {
        self.lifecycle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .active_channel_streams()
    }

    pub fn streams_for_channel(&self, channel_id: u32) -> Vec<VdoChannelStreamDto> {
        self.lifecycle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .streams_for_channel(channel_id)
    }

    pub(super) fn emit_sync_actions(&self, actions: Vec<LifecycleAction>) {
        for action in actions {
            match action {
                LifecycleAction::EmitDiscoveredChannels(channels) => {
                    for ch in channels {
                        let streams = self.streams_for_channel(ch);
                        let _ = self.event_tx.send(AppEvent::VdoDiscoveredStreamsUpdated {
                            channel_id: ch,
                            streams,
                        });
                    }
                    self.waker.wake();
                }
                LifecycleAction::RequestPassword(stream_id) => {
                    let _ = self
                        .event_tx
                        .send(AppEvent::VdoPasswordRequired { stream_id });
                    self.waker.wake();
                }
                _ => {}
            }
        }
    }

    pub(super) async fn execute_actions(&self, actions: Vec<LifecycleAction>) {
        for action in actions {
            match action {
                LifecycleAction::SendChannelMessage { channel_id, body } => {
                    if self.mumble.phase() == ConnectionPhase::Connected {
                        let target = ChatTarget {
                            channels: vec![channel_id],
                            ..ChatTarget::default()
                        };
                        if let Err(err) = self.mumble.send_text_message(&target, &body) {
                            let _ = self.event_tx.send(AppEvent::Notification {
                                level: NoticeLevel::Warning,
                                message: format!(
                                    "Failed to announce screen share in channel {channel_id}: {err}"
                                ),
                            });
                            self.waker.wake();
                        }
                    }
                }
                LifecycleAction::StopLocalShare { stream_id } => {
                    self.vdo_media.stop_outbound();
                    self.vdo_audio.stop_outbound(&self.live_media);
                    let _ = self.live_vdo.stop_publish(stream_id).await;
                }
                LifecycleAction::UnsubscribeStream(stream_id) => {
                    self.vdo_media.cleanup_stream(&stream_id);
                    self.vdo_audio.remove_stream(&stream_id);
                    let _ = self.live_vdo.unsubscribe(stream_id).await;
                }
                LifecycleAction::EmitDiscoveredChannels(channels) => {
                    self.emit_sync_actions(vec![LifecycleAction::EmitDiscoveredChannels(channels)]);
                }
                LifecycleAction::RequestPassword(stream_id) => {
                    self.emit_sync_actions(vec![LifecycleAction::RequestPassword(stream_id)]);
                }
            }
        }
    }
}

pub(super) fn preset_quality_summary(
    preset: &VdoPreset,
    custom_bitrate_kbps: Option<u32>,
) -> String {
    match preset {
        VdoPreset::P720_30 => match custom_bitrate_kbps {
            Some(kbps) => format!("720p30 ({kbps} kbps)"),
            None => "720p30".to_owned(),
        },
        VdoPreset::P720_60 => match custom_bitrate_kbps {
            Some(kbps) => format!("720p60 ({kbps} kbps)"),
            None => "720p60".to_owned(),
        },
        VdoPreset::P1080_30 => match custom_bitrate_kbps {
            Some(kbps) => format!("1080p30 ({kbps} kbps)"),
            None => "1080p30".to_owned(),
        },
        VdoPreset::P1080_60 => match custom_bitrate_kbps {
            Some(kbps) => format!("1080p60 ({kbps} kbps)"),
            None => "1080p60".to_owned(),
        },
        VdoPreset::Source => match custom_bitrate_kbps {
            Some(kbps) => format!("Source ({kbps} kbps)"),
            None => "Source".to_owned(),
        },
        VdoPreset::Custom { bitrate_kbps } => format!("{bitrate_kbps} kbps"),
    }
}

pub(super) fn default_channel_room(
    channel_id: u32,
) -> Result<VdoRoomId, emumble_core::EmumbleError> {
    VdoRoomId::new(format!("emumble_ch_{channel_id}")).map_err(Into::into)
}
