//! Screen capture source enumeration and thumbnail preview handlers.

use emumble_core::events::{
    AppEvent, CaptureSourceDto, CaptureSourceKindDto, CaptureThumbnailDto, NoticeLevel,
};
use emumble_media::CaptureSourceKind;

use crate::services::LiveServices;

use super::waker::EventEmitter;

pub(super) fn spawn_refresh_capture_sources(services: &LiveServices, events: &EventEmitter) {
    let media = services.media.clone();
    let emitter = events.clone();
    tokio::task::spawn_blocking(move || {
        let has_native_display_selector = media.has_native_display_selector();
        let sources = match media.list_sources() {
            Ok(list) => list,
            Err(err) => {
                emitter.emit(AppEvent::Notification {
                    level: NoticeLevel::Warning,
                    message: format!("Screen capture source enumeration unavailable: {err}"),
                });
                emitter.emit(AppEvent::CaptureSourcesUpdated {
                    sources: Vec::new(),
                    has_native_display_selector,
                });
                return;
            }
        };
        let mapped: Vec<CaptureSourceDto> = sources
            .into_iter()
            .map(|source| {
                let thumbnail = media
                    .grab_thumbnail(&source.id)
                    .ok()
                    .flatten()
                    .map(|thumb| CaptureThumbnailDto {
                        width: thumb.width,
                        height: thumb.height,
                        rgba8: thumb.rgba8.to_vec(),
                    });
                CaptureSourceDto {
                    id: source.id,
                    title: source.title,
                    kind: match source.kind {
                        CaptureSourceKind::Monitor => CaptureSourceKindDto::Monitor,
                        CaptureSourceKind::Window => CaptureSourceKindDto::Window,
                    },
                    width: source.width,
                    height: source.height,
                    thumbnail,
                }
            })
            .collect();
        emitter.emit(AppEvent::CaptureSourcesUpdated {
            sources: mapped,
            has_native_display_selector,
        });
    });
}
