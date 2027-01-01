//! Session teardown helpers for [`LiveVdoCoordinator`].

use std::sync::Arc;
use std::sync::atomic::Ordering;

use emumble_core::error::EmumbleError;

use super::{CoordinatorInner, PubEntry, SubEntry, remove_mapping_if_eq};
use crate::live::VdoCoordinatorEvent;
use crate::traits::{VdoError, VdoSignalingState, VdoStreamState};

pub(crate) async fn stop_publish_inner(
    inner: &Arc<CoordinatorInner>,
    stream_id: &str,
) -> Result<(), EmumbleError> {
    stop_publish_if_gen(inner, stream_id, None).await
}

pub(crate) async fn stop_publish_if_gen(
    inner: &Arc<CoordinatorInner>,
    stream_id: &str,
    expected_gen: Option<u64>,
) -> Result<(), EmumbleError> {
    let (entry, updated) = {
        let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        match expected_gen {
            None => {
                guard.pending_pub_gens.remove(stream_id);
            }
            Some(g) => {
                if guard.pending_pub_gens.get(stream_id) == Some(&g) {
                    guard.pending_pub_gens.remove(stream_id);
                }
                if guard
                    .publishers
                    .get(stream_id)
                    .is_none_or(|e| e.session.generation != g)
                {
                    return Ok(());
                }
            }
        }
        let entry = guard.publishers.remove(stream_id);
        if let Some(ref e) = entry {
            remove_mapping_if_eq(
                &mut guard.hashed_to_raw_pub,
                &e.session.hashed_stream_id,
                stream_id,
            );
        }
        guard.pub_metrics.remove(stream_id);
        let updated = guard.pub_stream_infos.get_mut(stream_id).map(|info| {
            info.state = VdoStreamState::Stopped;
            info.clone()
        });
        (entry, updated)
    };
    let Some(mut entry) = entry else {
        return Err(VdoError::StreamNotFound(stream_id.to_owned()).into());
    };
    if let Some(task) = entry.signal_task.take() {
        task.abort();
    }
    entry.signaling.stop_seed(&entry.session.hashed_stream_id);
    entry.session.close_all().await;
    entry.signaling.disconnect().await;
    inner.recompute_signaling_state();
    if let Some(info) = updated {
        inner.emit(VdoCoordinatorEvent::StreamUpdated(info));
    }
    inner.emit(VdoCoordinatorEvent::PeerClosed {
        stream_id: stream_id.to_owned(),
        reason: "publish stopped".to_owned(),
    });
    Ok(())
}

pub(crate) async fn unsubscribe_inner(
    inner: &Arc<CoordinatorInner>,
    stream_id: &str,
) -> Result<(), EmumbleError> {
    unsubscribe_with_reason_if_gen(inner, stream_id, "unsubscribed".to_owned(), None).await
}

pub(crate) async fn unsubscribe_with_reason_if_gen(
    inner: &Arc<CoordinatorInner>,
    stream_id: &str,
    reason: String,
    expected_gen: Option<u64>,
) -> Result<(), EmumbleError> {
    let (entry, updated) = {
        let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        match expected_gen {
            None => {
                guard.pending_sub_gens.remove(stream_id);
            }
            Some(g) => {
                if guard.pending_sub_gens.get(stream_id) == Some(&g) {
                    guard.pending_sub_gens.remove(stream_id);
                }
                if guard
                    .subscribers
                    .get(stream_id)
                    .is_none_or(|e| e.session.generation != g)
                {
                    return Ok(());
                }
            }
        }
        let entry = guard.subscribers.remove(stream_id);
        if let Some(ref e) = entry {
            remove_mapping_if_eq(
                &mut guard.hashed_to_raw_sub,
                &e.session.hashed_stream_id,
                stream_id,
            );
        }
        guard.pending_retry_subs.remove(stream_id);
        guard.sub_metrics.remove(stream_id);
        let updated = guard.sub_stream_infos.get_mut(stream_id).map(|info| {
            info.state = VdoStreamState::Stopped;
            info.clone()
        });
        (entry, updated)
    };
    let Some(mut entry) = entry else {
        return Err(VdoError::StreamNotFound(stream_id.to_owned()).into());
    };
    if let Some(task) = entry.signal_task.take() {
        task.abort();
    }
    entry.signaling.stop_play(&entry.session.hashed_stream_id);
    entry.session.close().await;
    entry.signaling.disconnect().await;
    inner.recompute_signaling_state();
    if let Some(info) = updated {
        inner.emit(VdoCoordinatorEvent::StreamUpdated(info));
    }
    inner.emit(VdoCoordinatorEvent::PeerClosed {
        stream_id: stream_id.to_owned(),
        reason,
    });
    Ok(())
}

pub(crate) async fn teardown_all(inner: &Arc<CoordinatorInner>) {
    inner.session_gen.fetch_add(1, Ordering::AcqRel);
    inner.teardown_gen.fetch_add(1, Ordering::AcqRel);
    let (pubs, subs, signaling, task) = {
        let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.tearing_down = true;
        guard.signaling_state = VdoSignalingState::Disconnecting;
        guard.room_signaling_state = VdoSignalingState::Disconnected;
        guard.room_id = None;
        guard.peer_cfg_cache = None;
        guard.pending_pub_gens.clear();
        guard.pending_sub_gens.clear();
        guard.hashed_to_raw_pub.clear();
        guard.hashed_to_raw_sub.clear();
        guard.pending_retry_subs.clear();
        guard.pub_metrics.clear();
        guard.sub_metrics.clear();
        for info in guard.pub_stream_infos.values_mut() {
            info.state = VdoStreamState::Stopped;
        }
        for info in guard.sub_stream_infos.values_mut() {
            info.state = VdoStreamState::Stopped;
        }
        let pubs: Vec<PubEntry> = guard.publishers.drain().map(|(_, e)| e).collect();
        let subs: Vec<SubEntry> = guard.subscribers.drain().map(|(_, e)| e).collect();
        let sig = guard.signaling.take();
        let task = inner
            .signal_task
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        (pubs, subs, sig, task)
    };
    inner.emit(VdoCoordinatorEvent::SignalingStateChanged(
        VdoSignalingState::Disconnecting,
    ));
    for mut p in pubs {
        if let Some(h) = p.signal_task.take() {
            h.abort();
        }
        p.session.close_all().await;
        p.signaling.disconnect().await;
    }
    for mut s in subs {
        if let Some(h) = s.signal_task.take() {
            h.abort();
        }
        s.session.close().await;
        s.signaling.disconnect().await;
    }
    if let Some(handle) = task {
        handle.abort();
    }
    if let Some(sig) = signaling {
        sig.disconnect().await;
    }
    let next = {
        let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.tearing_down = false;
        let next = super::aggregate_state(&guard);
        guard.signaling_state = next;
        next
    };
    inner.emit(VdoCoordinatorEvent::SignalingStateChanged(next));
}
