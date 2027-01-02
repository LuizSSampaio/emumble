//! Observer factories bridging WebRTC publisher/viewer sessions to
//! [`LiveVdoCoordinator`](super::coordinator::LiveVdoCoordinator).

use std::sync::Arc;

use super::VdoCoordinatorEvent;
use super::signal_dispatch::mark_publisher_idle_if_empty;
use super::state::{CoordinatorInner, unsubscribe_with_reason_if_gen};
use crate::traits::VdoStreamState;
use crate::webrtc::{PublisherObserver, ViewerObserver};

pub(crate) fn build_pub_observer(
    inner: &Arc<CoordinatorInner>,
    generation: u64,
) -> Arc<PublisherObserver> {
    let i_metrics = Arc::clone(inner);
    let i_closed = Arc::clone(inner);
    let kf_sink = Arc::clone(&inner.keyframe_sink);
    Arc::new(PublisherObserver {
        on_metrics: Arc::new(move |stream_id, metrics, ice_state| {
            if !i_metrics.is_pub_current(stream_id, generation) {
                return;
            }
            i_metrics
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .pub_metrics
                .insert(stream_id.to_owned(), metrics.clone());
            i_metrics.emit(VdoCoordinatorEvent::MetricsUpdated {
                stream_id: stream_id.to_owned(),
                metrics,
                ice_state,
            });
        }),
        on_peer_closed: Arc::new(move |stream_id, peer_uuid, reason| {
            if !i_closed.is_pub_current(stream_id, generation) {
                return;
            }
            let session = i_closed
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .publishers
                .get(stream_id)
                .map(|entry| Arc::clone(&entry.session));
            if let Some(session) = session {
                let peer_owned = peer_uuid.to_owned();
                let ic = Arc::clone(&i_closed);
                let sid = stream_id.to_owned();
                tokio::spawn(async move {
                    session.remove_peer(&peer_owned).await;
                    mark_publisher_idle_if_empty(&ic, &sid, generation);
                });
            }
            i_closed.emit(VdoCoordinatorEvent::PeerClosed {
                stream_id: stream_id.to_owned(),
                reason,
            });
        }),
        keyframe_sink: kf_sink,
    })
}

pub(crate) fn build_sub_observer(
    inner: &Arc<CoordinatorInner>,
    generation: u64,
) -> Arc<ViewerObserver> {
    let i_metrics = Arc::clone(inner);
    let i_active = Arc::clone(inner);
    let i_closed = Arc::clone(inner);
    Arc::new(ViewerObserver {
        video_sink: Arc::clone(&inner.video_sink),
        audio_sink: Arc::clone(&inner.audio_sink),
        on_metrics: Arc::new(move |stream_id, metrics, ice_state| {
            if !i_metrics.is_sub_current(stream_id, generation) {
                return;
            }
            i_metrics
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .sub_metrics
                .insert(stream_id.to_owned(), metrics.clone());
            i_metrics.emit(VdoCoordinatorEvent::MetricsUpdated {
                stream_id: stream_id.to_owned(),
                metrics,
                ice_state,
            });
        }),
        on_active: Arc::new(move |stream_id, peer_uuid, codec, has_audio| {
            if !i_active.is_sub_current(stream_id, generation) {
                return;
            }
            let updated = {
                let mut guard = i_active.state.lock().unwrap_or_else(|e| e.into_inner());
                guard.sub_stream_infos.get_mut(stream_id).map(|info| {
                    info.peer_id = Some(peer_uuid.to_owned());
                    info.state = VdoStreamState::Active;
                    if codec.is_some() {
                        info.video_codec = codec;
                    }
                    if has_audio {
                        info.has_audio = true;
                    }
                    info.clone()
                })
            };
            if let Some(info) = updated {
                i_active.emit(VdoCoordinatorEvent::StreamUpdated(info));
            }
        }),
        on_peer_closed: Arc::new(move |stream_id, reason| {
            if !i_closed.is_sub_current(stream_id, generation) {
                return;
            }
            let ic = Arc::clone(&i_closed);
            let sid = stream_id.to_owned();
            tokio::spawn(async move {
                let _ = unsubscribe_with_reason_if_gen(&ic, &sid, reason, Some(generation)).await;
            });
        }),
    })
}
