//! Non-blocking VDO.ninja screen share, subscription, and per-stream audio command handlers.

use emumble_core::events::{VdoPublishStartDto, VdoSubscribeArgsDto};
use emumble_core::{AppEvent, BackendCommand, NoticeLevel};

use crate::services::LiveServices;

use super::waker::EventEmitter;

pub(super) fn shutdown_vdo_sync(services: &LiveServices) {
    services.vdo_media.stop_outbound();
    services.vdo_media.clear_all_streams();
    services.vdo_audio.stop_outbound(&services.live_media);
    services.vdo_audio.clear_all_streams();
}

pub(super) fn try_handle_vdo_command(
    services: &LiveServices,
    cmd: BackendCommand,
    events: &EventEmitter,
) -> Option<BackendCommand> {
    match cmd {
        BackendCommand::StartScreenShare(dto) => {
            spawn_start_screen_share(services, dto, events);
            None
        }
        BackendCommand::StopScreenShare => {
            spawn_stop_screen_share(services, events);
            None
        }
        BackendCommand::SetLocalSharePreviewPaused(paused) => {
            services.vdo_media.set_local_preview_paused(paused);
            None
        }
        BackendCommand::SubscribeVdoStream(dto) => {
            spawn_subscribe_vdo_stream(services, dto, events);
            None
        }
        BackendCommand::UnsubscribeVdoStream { stream_id } => {
            spawn_unsubscribe_vdo_stream(services, stream_id, events);
            None
        }
        BackendCommand::SetVdoStreamGainMillis {
            stream_id,
            gain_millis,
        } => {
            handle_set_vdo_stream_gain(services, &stream_id, gain_millis, events);
            None
        }
        BackendCommand::SetVdoStreamMuted { stream_id, muted } => {
            handle_set_vdo_stream_muted(services, &stream_id, muted, events);
            None
        }
        other => Some(other),
    }
}

pub(super) fn spawn_start_screen_share(
    services: &LiveServices,
    dto: VdoPublishStartDto,
    events: &EventEmitter,
) {
    if let Err(err) = dto.validate().and_then(|()| {
        emumble_media::validate_non_empty_id("source_id", &dto.source_id).map_err(Into::into)
    }) {
        events.emit(AppEvent::Notification {
            level: NoticeLevel::Error,
            message: err.to_string(),
        });
        return;
    }

    let lifecycle = services.vdo_lifecycle.clone();
    let gen_id = lifecycle.reserve_share_generation();
    let emitter = events.clone();
    tokio::spawn(async move {
        if let Err(err) = lifecycle.start_screen_share_with_gen(dto, gen_id).await {
            emitter.emit(AppEvent::Notification {
                level: NoticeLevel::Error,
                message: err.to_string(),
            });
        }
    });
}

pub(super) fn spawn_stop_screen_share(services: &LiveServices, events: &EventEmitter) {
    let lifecycle = services.vdo_lifecycle.clone();
    lifecycle.invalidate_share_generation();
    let emitter = events.clone();
    tokio::spawn(async move {
        if let Err(err) = lifecycle.stop_screen_share().await {
            emitter.emit(AppEvent::Notification {
                level: NoticeLevel::Error,
                message: err.to_string(),
            });
        }
    });
}

pub(super) fn spawn_subscribe_vdo_stream(
    services: &LiveServices,
    dto: VdoSubscribeArgsDto,
    events: &EventEmitter,
) {
    if let Err(err) = dto.validate().and_then(|()| {
        emumble_media::validate_non_empty_id("stream_id", &dto.stream_id).map_err(Into::into)
    }) {
        events.emit(AppEvent::Notification {
            level: NoticeLevel::Error,
            message: err.to_string(),
        });
        return;
    }

    let lifecycle = services.vdo_lifecycle.clone();
    let emitter = events.clone();
    tokio::spawn(async move {
        if let Err(err) = lifecycle.subscribe_stream(dto).await {
            emitter.emit(AppEvent::Notification {
                level: NoticeLevel::Error,
                message: err.to_string(),
            });
        }
    });
}

pub(super) fn spawn_unsubscribe_vdo_stream(
    services: &LiveServices,
    stream_id: String,
    events: &EventEmitter,
) {
    if let Err(err) = emumble_media::validate_non_empty_id("stream_id", &stream_id) {
        events.emit(AppEvent::Notification {
            level: NoticeLevel::Error,
            message: err.to_string(),
        });
        return;
    }

    let lifecycle = services.vdo_lifecycle.clone();
    let emitter = events.clone();
    tokio::spawn(async move {
        if let Err(err) = lifecycle.unsubscribe_stream(&stream_id).await {
            emitter.emit(AppEvent::Notification {
                level: NoticeLevel::Error,
                message: err.to_string(),
            });
        }
    });
}

pub(super) fn handle_set_vdo_stream_gain(
    services: &LiveServices,
    stream_id: &str,
    gain_millis: u16,
    events: &EventEmitter,
) {
    if let Err(err) = emumble_media::validate_non_empty_id("stream_id", stream_id) {
        events.emit(AppEvent::Notification {
            level: NoticeLevel::Error,
            message: err.to_string(),
        });
        return;
    }
    if gain_millis > 2_000 {
        events.emit(AppEvent::Notification {
            level: NoticeLevel::Error,
            message: format!("invalid stream gain {gain_millis} (must be within 0..=2000)"),
        });
        return;
    }
    services
        .vdo_lifecycle
        .set_stream_gain_millis(stream_id, gain_millis);
}

pub(super) fn handle_set_vdo_stream_muted(
    services: &LiveServices,
    stream_id: &str,
    muted: bool,
    events: &EventEmitter,
) {
    if let Err(err) = emumble_media::validate_non_empty_id("stream_id", stream_id) {
        events.emit(AppEvent::Notification {
            level: NoticeLevel::Error,
            message: err.to_string(),
        });
        return;
    }
    services.vdo_lifecycle.set_stream_muted(stream_id, muted);
}
