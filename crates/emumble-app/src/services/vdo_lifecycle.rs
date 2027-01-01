//! Cross-domain VDO.ninja room, publishing, subscription, and Mumble discovery lifecycle.

mod actions;
mod events;
mod subscribe;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use emumble_core::EmumbleError;
use emumble_core::config::VdoSettings;
use emumble_core::events::{AppEvent, NoticeLevel, UiWaker, VdoPublishStartDto};
use emumble_media::LiveMediaPipeline;
use emumble_mumble::LiveMumbleClient;
use emumble_vdo::protocol::sanitize::{PasswordMode, sanitize_stream_id};
use emumble_vdo::{
    ChannelStreamLifecycle, LiveVdoCoordinator, LocalShareConfig, VdoPublishRequest, VdoRoomId,
    VdoSignalingConfig,
};
use tokio::sync::mpsc;

use self::actions::{default_channel_room, preset_quality_summary};
use super::vdo_audio::VdoAudioBridge;
use super::vdo_media_bridge::{VdoMediaBridge, media_to_vdo_codec};

/// Coordinates [`ChannelStreamLifecycle`], [`LiveVdoCoordinator`], media/audio bridges, and Mumble.
pub struct VdoChannelLifecycle {
    pub(super) lifecycle: Mutex<ChannelStreamLifecycle>,
    pub(super) mumble: Arc<LiveMumbleClient>,
    pub(super) live_vdo: Arc<LiveVdoCoordinator>,
    pub(super) live_media: Arc<LiveMediaPipeline>,
    pub(super) vdo_media: Arc<VdoMediaBridge>,
    pub(super) vdo_audio: Arc<VdoAudioBridge>,
    pub(super) config_store: Option<Arc<Mutex<emumble_core::ConfigStore>>>,
    pub(super) event_tx: mpsc::UnboundedSender<AppEvent>,
    pub(super) waker: Arc<dyn UiWaker>,
    pub(super) signaling_override: Mutex<Option<VdoSignalingConfig>>,
    pub(super) settings_override: Mutex<Option<VdoSettings>>,
    pub(super) active_room: Mutex<Option<VdoRoomId>>,
    pub(super) share_op_lock: tokio::sync::Mutex<()>,
    share_generation: AtomicU64,
    pub(super) sub_generations: Mutex<std::collections::HashMap<String, u64>>,
}

/// Construction arguments for [`VdoChannelLifecycle`].
pub struct VdoChannelLifecycleArgs {
    pub mumble: Arc<LiveMumbleClient>,
    pub live_vdo: Arc<LiveVdoCoordinator>,
    pub live_media: Arc<LiveMediaPipeline>,
    pub vdo_media: Arc<VdoMediaBridge>,
    pub vdo_audio: Arc<VdoAudioBridge>,
    pub config_store: Option<Arc<Mutex<emumble_core::ConfigStore>>>,
    pub event_tx: mpsc::UnboundedSender<AppEvent>,
    pub waker: Arc<dyn UiWaker>,
}

impl VdoChannelLifecycle {
    pub fn new(args: VdoChannelLifecycleArgs) -> Self {
        Self {
            lifecycle: Mutex::new(ChannelStreamLifecycle::new()),
            mumble: args.mumble,
            live_vdo: args.live_vdo,
            live_media: args.live_media,
            vdo_media: args.vdo_media,
            vdo_audio: args.vdo_audio,
            config_store: args.config_store,
            event_tx: args.event_tx,
            waker: args.waker,
            signaling_override: Mutex::new(None),
            settings_override: Mutex::new(None),
            active_room: Mutex::new(None),
            share_op_lock: tokio::sync::Mutex::new(()),
            share_generation: AtomicU64::new(0),
            sub_generations: Mutex::new(std::collections::HashMap::new()),
        }
    }

    /// Atomically reserves a new screen-share generation token for an upcoming start.
    pub fn reserve_share_generation(&self) -> u64 {
        self.share_generation.fetch_add(1, Ordering::AcqRel) + 1
    }

    /// Atomically invalidates any in-flight screen-share start operation.
    pub fn invalidate_share_generation(&self) {
        self.share_generation.fetch_add(1, Ordering::AcqRel);
    }

    fn is_share_gen_current(&self, gen_id: u64) -> bool {
        self.share_generation.load(Ordering::Acquire) == gen_id
    }

    async fn abort_outbound(&self, stream_id: Option<&str>) {
        self.vdo_media.stop_outbound();
        self.vdo_audio.stop_outbound(&self.live_media);
        if let Some(stream_id) = stream_id {
            let _ = emumble_vdo::VdoCoordinator::stop_publish(
                self.live_vdo.as_ref(),
                stream_id.to_owned(),
            )
            .await;
        }
    }

    /// Starts screen capture, optional desktop audio loopback, WebRTC publish, and Mumble discovery.
    pub async fn start_screen_share(&self, dto: VdoPublishStartDto) -> Result<(), EmumbleError> {
        let gen_id = self.reserve_share_generation();
        self.start_screen_share_with_gen(dto, gen_id).await
    }

    /// Starts screen capture for a pre-reserved `gen_id`, aborting cleanly if superseded by stop.
    pub async fn start_screen_share_with_gen(
        &self,
        dto: VdoPublishStartDto,
        gen_id: u64,
    ) -> Result<(), EmumbleError> {
        dto.validate()?;
        emumble_media::validate_non_empty_id("source_id", &dto.source_id)?;
        let password_mode = PasswordMode::from_parts(dto.password.as_deref(), dto.no_password)?;

        let _op_guard = self.share_op_lock.lock().await;
        if !self.is_share_gen_current(gen_id) {
            return Ok(());
        }

        let channel_id = {
            let guard = self.lifecycle.lock().unwrap_or_else(|e| e.into_inner());
            dto.channel_id.or_else(|| guard.active_channel_id())
        }
        .ok_or_else(|| {
            EmumbleError::validation(
                "join a Mumble channel or specify channel_id before starting screen share",
            )
        })?;

        self.stop_local_share_locked().await;
        if !self.is_share_gen_current(gen_id) {
            return Ok(());
        }

        let settings = self.current_vdo_settings();
        let stream_id = sanitize_stream_id("");
        let room_id = default_channel_room(channel_id)?;
        let codec_kind = self.vdo_media.resolve_codec_for(dto.codec, dto.encoder);
        let vdo_codec = media_to_vdo_codec(codec_kind);

        self.vdo_media
            .start_outbound_async(
                &dto,
                stream_id.clone(),
                settings.custom_bitrate_kbps,
                codec_kind,
                gen_id,
            )
            .await?;

        let has_audio = if dto.include_system_audio {
            match self.vdo_audio.start_outbound(&self.live_media) {
                Ok(()) => true,
                Err(err) => {
                    let _ = self.event_tx.send(AppEvent::Notification {
                        level: NoticeLevel::Warning,
                        message: format!(
                            "Desktop audio loopback unavailable ({err}); sharing video only."
                        ),
                    });
                    self.waker.wake();
                    false
                }
            }
        } else {
            false
        };

        if !self.is_share_gen_current(gen_id) {
            self.abort_outbound(None).await;
            return Ok(());
        }

        let publish_req = VdoPublishRequest {
            room_id: room_id.clone(),
            stream_id: stream_id.clone(),
            label: dto.label.clone(),
            channel_id: Some(channel_id),
            has_audio,
            password: dto.password.clone(),
            preferred_codec: Some(vdo_codec),
        };
        let sig_cfg = self.signaling_config();
        if let Err(err) = self
            .live_vdo
            .start_publish_with_config(sig_cfg, publish_req, password_mode.clone())
            .await
        {
            self.abort_outbound(None).await;
            return Err(err);
        }
        let quality_summary = preset_quality_summary(&dto.preset, settings.custom_bitrate_kbps);
        let share_cfg = LocalShareConfig {
            stream_id: stream_id.clone(),
            room_id: Some(room_id.clone()),
            channel_id,
            label: dto.label,
            quality_summary,
            has_audio,
            password_mode,
            include_password_in_invite: dto.include_password_in_invite,
            channel_switch_policy: dto.channel_switch_policy,
        };
        let start_res = {
            let mut guard = self.lifecycle.lock().unwrap_or_else(|e| e.into_inner());
            if !self.is_share_gen_current(gen_id) {
                None
            } else {
                Some(guard.start_local_share(share_cfg))
            }
        };
        let Some(start_res) = start_res else {
            self.abort_outbound(Some(&stream_id)).await;
            return Ok(());
        };
        let actions = match start_res {
            Ok(actions) => actions,
            Err(err) => {
                self.abort_outbound(Some(&stream_id)).await;
                return Err(err);
            }
        };
        *self.active_room.lock().unwrap_or_else(|e| e.into_inner()) = Some(room_id);
        self.execute_actions(actions).await;
        Ok(())
    }

    async fn stop_local_share_locked(&self) {
        self.vdo_media.stop_outbound();
        self.vdo_audio.stop_outbound(&self.live_media);
        *self.active_room.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let actions = self
            .lifecycle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .stop_local_share();
        self.execute_actions(actions).await;
    }

    /// Stops the active local screen share, capture/loopback, and announces `op=stop`.
    pub async fn stop_screen_share(&self) -> Result<(), EmumbleError> {
        self.invalidate_share_generation();
        let _op_guard = self.share_op_lock.lock().await;
        self.stop_local_share_locked().await;
        Ok(())
    }

    /// Stops the local share only if `expected_gen` still owns the active share lifecycle.
    pub async fn stop_screen_share_if_gen(
        &self,
        expected_gen: u64,
        reason: String,
    ) -> Result<(), EmumbleError> {
        let invalidated_gen = expected_gen.wrapping_add(1);
        if self
            .share_generation
            .compare_exchange(
                expected_gen,
                invalidated_gen,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_err()
        {
            return Ok(());
        }
        let _ = self.event_tx.send(AppEvent::Notification {
            level: NoticeLevel::Warning,
            message: format!("Screen share ended: {reason}"),
        });
        self.waker.wake();
        let _op_guard = self.share_op_lock.lock().await;
        if self.share_generation.load(Ordering::Acquire) == invalidated_gen {
            self.stop_local_share_locked().await;
        }
        Ok(())
    }
}
