//! Background Mumble + VDO.ninja event forwarding and DTO mapping for [`LiveBackendHandler`].

use std::sync::Arc;
use std::time::Duration;

use emumble_core::config::SoundEffect;
use emumble_core::events::{
    AppEvent, BackendCommand, ConnectionPhase, NoticeLevel, VdoMetricsDto, VdoRoleDto,
    VdoSignalingStateDto, VdoStreamInfoDto, VdoStreamStateDto, VdoVideoCodecDto,
};
use emumble_mumble::MumbleClient;
use emumble_vdo::{
    VdoCoordinatorEvent, VdoRole, VdoSignalingState, VdoStreamInfo, VdoStreamState, VdoVideoCodec,
    WebRtcMetrics,
};
use tokio::sync::broadcast;

use crate::services::LiveServices;

use super::audio_ops::{spawn_sound_effect, spawn_sync_audio_streams};
use super::live_ops::spawn_session_command;
use super::vdo_ops::shutdown_vdo_sync;
use super::waker::EventEmitter;

pub(super) fn perform_live_shutdown(services: &LiveServices) {
    services.set_preview_active(false);
    services.ptt.shutdown();
    let _ = services.stop_audio_streams();
    shutdown_vdo_sync(services);
    let vdo_lifecycle = Arc::clone(&services.vdo_lifecycle);
    let mumble = Arc::clone(&services.mumble);
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        let fut = async move {
            let _ = tokio::time::timeout(Duration::from_secs(2), async move {
                vdo_lifecycle.shutdown().await;
                let _ = mumble.shutdown().await;
            })
            .await;
        };
        if handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread {
            tokio::task::block_in_place(|| handle.block_on(fut));
        } else {
            handle.spawn(fut);
        }
    }
}

pub(super) fn handle_self_audio_flag(
    services: &LiveServices,
    is_mute: bool,
    enabled: bool,
    events: &EventEmitter,
) {
    let audio_res = if is_mute {
        services.audio.set_self_muted(enabled)
    } else {
        services
            .audio
            .set_self_deafened(enabled)
            .and_then(|()| services.audio.set_self_muted(enabled))
    };
    let audio_ok = audio_res.is_ok();
    if let Err(err) = audio_res {
        events.emit(AppEvent::Notification {
            level: NoticeLevel::Error,
            message: err.to_string(),
        });
    }
    let vp = services.mumble.voice_pipeline();
    if is_mute {
        vp.set_self_mute(enabled);
    } else {
        vp.set_self_deaf(enabled);
        vp.set_self_mute(enabled);
    }
    if services.mumble.phase() == ConnectionPhase::Connected {
        let cmd = if is_mute {
            BackendCommand::SetSelfMute(enabled)
        } else {
            BackendCommand::SetSelfDeaf(enabled)
        };
        spawn_session_command(&services.mumble, cmd, events);
    }
    if audio_ok {
        let effect = if is_mute {
            SoundEffect::Mute
        } else {
            SoundEffect::Deafen
        };
        spawn_sound_effect(services, effect, events);
    }
}

pub(super) fn spawn_live_forwarders(services: &LiveServices, events: &EventEmitter) {
    if let Some(mut rx) = services.take_event_rx() {
        let emitter = events.clone();
        let svc = services.clone();
        tokio::spawn(async move {
            while let Some(mut ev) = rx.recv().await {
                svc.audio_bridge.on_app_event(&ev);
                if let Some(effect) = svc.sound_effects.cue_for_event(&ev) {
                    spawn_sound_effect(&svc, effect, &emitter);
                }
                match &mut ev {
                    AppEvent::ConnectionStateChanged(ConnectionPhase::Connecting) => {
                        svc.set_pending_connect(false);
                    }
                    AppEvent::ConnectionStateChanged(ConnectionPhase::Connected) => {
                        svc.set_pending_connect(false);
                        spawn_sync_audio_streams(&svc, &emitter);
                    }
                    AppEvent::ConnectionStateChanged(ConnectionPhase::Disconnected) => {
                        if !svc.has_pending_connect()
                            && svc.mumble.phase() == ConnectionPhase::Disconnected
                        {
                            svc.audio_bridge.set_active_bookmark_id(None);
                        }
                        spawn_sync_audio_streams(&svc, &emitter);
                        svc.vdo_lifecycle.on_mumble_disconnected().await;
                    }
                    AppEvent::ServerSynced(snapshot) => {
                        svc.vdo_lifecycle.on_server_snapshot(snapshot);
                    }
                    AppEvent::ServerConfigUpdated(config) => {
                        svc.vdo_lifecycle.on_server_config_updated(config);
                    }
                    AppEvent::TextMessageReceived(msg) => {
                        svc.vdo_lifecycle.on_text_message(msg).await;
                    }
                    AppEvent::UserUpdated(user) => {
                        svc.vdo_lifecycle.on_user_updated(user).await;
                    }
                    AppEvent::UserRemoved { session, .. } => {
                        svc.vdo_lifecycle.on_user_removed(*session).await;
                    }
                    AppEvent::AudioHealthUpdated(health) => {
                        svc.normalize_audio_health(health);
                    }
                    _ => {}
                }
                let _ = emitter.emit(ev);
            }
        });
    }

    let mut vdo_rx = services.live_vdo.subscribe_events();
    let vdo_emitter = events.clone();
    let vdo_svc = services.clone();
    tokio::spawn(async move {
        loop {
            match vdo_rx.recv().await {
                Ok(ev) => forward_vdo_event(&vdo_svc, &vdo_emitter, ev).await,
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });
}

async fn forward_vdo_event(
    services: &LiveServices,
    emitter: &EventEmitter,
    ev: VdoCoordinatorEvent,
) {
    match ev {
        VdoCoordinatorEvent::SignalingStateChanged(state) => {
            emitter.emit(AppEvent::VdoSignalingStateChanged(map_signaling_state(
                state,
            )));
        }
        VdoCoordinatorEvent::StreamUpdated(info) => {
            emitter.emit(AppEvent::VdoStreamUpdated(map_stream_info(info)));
        }
        VdoCoordinatorEvent::MetricsUpdated {
            stream_id,
            metrics,
            ice_state,
        } => {
            emitter.emit(AppEvent::VdoStreamMetricsUpdated {
                stream_id,
                metrics: map_metrics(metrics, ice_state),
            });
        }
        VdoCoordinatorEvent::PeerClosed { stream_id, reason } => {
            if reason != "unsubscribed" && reason != "publish stopped" {
                services.vdo_lifecycle.on_peer_closed(&stream_id).await;
            }
        }
        VdoCoordinatorEvent::PasswordFailed { stream_id } => {
            services.vdo_lifecycle.on_password_failed(&stream_id).await;
        }
    }
}

fn map_signaling_state(state: VdoSignalingState) -> VdoSignalingStateDto {
    match state {
        VdoSignalingState::Disconnected => VdoSignalingStateDto::Disconnected,
        VdoSignalingState::Connecting => VdoSignalingStateDto::Connecting,
        VdoSignalingState::Connected => VdoSignalingStateDto::Connected,
        VdoSignalingState::Reconnecting => VdoSignalingStateDto::Reconnecting,
        VdoSignalingState::Disconnecting => VdoSignalingStateDto::Disconnecting,
    }
}

fn map_stream_state(state: VdoStreamState) -> VdoStreamStateDto {
    match state {
        VdoStreamState::Announced => VdoStreamStateDto::Announced,
        VdoStreamState::Negotiating => VdoStreamStateDto::Negotiating,
        VdoStreamState::Active => VdoStreamStateDto::Active,
        VdoStreamState::Stopped => VdoStreamStateDto::Stopped,
        VdoStreamState::Failed => VdoStreamStateDto::Failed,
    }
}

fn map_role(role: VdoRole) -> VdoRoleDto {
    match role {
        VdoRole::Publish => VdoRoleDto::Publish,
        VdoRole::Subscribe => VdoRoleDto::Subscribe,
    }
}

fn map_codec(codec: VdoVideoCodec) -> VdoVideoCodecDto {
    match codec {
        VdoVideoCodec::H264 => VdoVideoCodecDto::H264,
        VdoVideoCodec::Vp8 => VdoVideoCodecDto::Vp8,
        VdoVideoCodec::Vp9 => VdoVideoCodecDto::Vp9,
        VdoVideoCodec::Av1 => VdoVideoCodecDto::Av1,
    }
}

fn map_stream_info(info: VdoStreamInfo) -> VdoStreamInfoDto {
    VdoStreamInfoDto {
        stream_id: info.stream_id,
        room_id: info.room_id.into_inner(),
        label: info.label,
        peer_id: info.peer_id,
        publisher_name: info.publisher_name,
        role: map_role(info.role),
        state: map_stream_state(info.state),
        channel_id: info.channel_id,
        has_audio: info.has_audio,
        password_protected: info.password_protected,
        video_codec: info.video_codec.map(map_codec),
        width: info.width,
        height: info.height,
        generation: info.generation,
    }
}

fn map_metrics(metrics: WebRtcMetrics, ice_state: String) -> VdoMetricsDto {
    let fps_centi = (metrics.fps.max(0.0) * 100.0).round() as u32;
    let packet_loss_bp = (metrics.packet_loss_pct.clamp(0.0, 100.0) * 100.0).round() as u16;
    VdoMetricsDto {
        rtt_ms: metrics.rtt_ms,
        bitrate_kbps: metrics.bitrate_kbps,
        fps_centi,
        width: metrics.width,
        height: metrics.height,
        packet_loss_bp,
        ice_state,
    }
}
