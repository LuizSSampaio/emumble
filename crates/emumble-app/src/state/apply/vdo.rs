//! VDO.ninja signaling, discovery, metrics, and frame availability [`AppEvent`] state reducer.

use emumble_core::{AppEvent, VdoRoleDto, VdoStreamStateDto};

use super::super::AppState;

fn drop_watched_stream(state: &mut AppState, stream_id: &str) -> bool {
    let removed = state.chat.watched_streams.remove(stream_id);
    let cleared_focus = if state.stage.focused_stream.as_deref() == Some(stream_id) {
        state.stage.focused_stream = None;
        true
    } else {
        false
    };
    removed || cleared_focus
}

pub(super) fn apply_vdo_event(state: &mut AppState, event: AppEvent) -> bool {
    match event {
        AppEvent::VdoSignalingStateChanged(sig_state) => {
            if state.vdo_signaling_state == sig_state {
                false
            } else {
                state.vdo_signaling_state = sig_state;
                true
            }
        }
        AppEvent::VdoDiscoveredStreamsUpdated {
            channel_id,
            streams,
        } => {
            if let Some(prompt_sid) = state.vdo_password_prompt_stream.as_deref() {
                let still_locked = streams
                    .iter()
                    .any(|s| s.stream_id == prompt_sid && s.password_protected && !s.unlocked);
                if !still_locked
                    && state
                        .vdo_channel_streams
                        .get(&channel_id)
                        .is_some_and(|prev| prev.iter().any(|s| s.stream_id == prompt_sid))
                {
                    state.vdo_password_prompt_stream = None;
                }
            }
            let removed_ids: Vec<String> = state
                .vdo_channel_streams
                .get(&channel_id)
                .map(|prev| {
                    prev.iter()
                        .filter(|old| !streams.iter().any(|cur| cur.stream_id == old.stream_id))
                        .map(|old| old.stream_id.clone())
                        .collect()
                })
                .unwrap_or_default();
            let mut pruned = false;
            for sid in removed_ids {
                pruned |= drop_watched_stream(state, &sid);
            }
            let list_changed = if streams.is_empty() {
                state.vdo_channel_streams.remove(&channel_id).is_some()
            } else if state.vdo_channel_streams.get(&channel_id) == Some(&streams) {
                false
            } else {
                state.vdo_channel_streams.insert(channel_id, streams);
                true
            };
            list_changed || pruned
        }
        AppEvent::VdoStreamUpdated(info) => {
            if info.role == VdoRoleDto::Subscribe
                && info
                    .generation
                    .is_some_and(|g| g < state.chat.watch_generation(&info.stream_id))
            {
                return false;
            }
            let mut changed = false;
            if matches!(
                info.state,
                VdoStreamStateDto::Stopped | VdoStreamStateDto::Failed
            ) {
                changed |= state.vdo_metrics.remove(&info.stream_id).is_some();
                changed |= state.vdo_frames.remove(&info.stream_id).is_some();
                if info.role == VdoRoleDto::Subscribe {
                    changed |= drop_watched_stream(state, &info.stream_id);
                } else if info.role == VdoRoleDto::Publish {
                    if state.stage.share_audio_muted {
                        state.stage.share_audio_muted = false;
                        changed = true;
                    }
                    if state.stage.local_preview_paused {
                        state.stage.local_preview_paused = false;
                        changed = true;
                    }
                    if state.stage.focused_stream.as_deref() == Some(info.stream_id.as_str()) {
                        state.stage.focused_stream = None;
                        changed = true;
                    }
                }
            }
            let sid = info.stream_id.clone();
            if state.vdo_streams.get(&sid) != Some(&info) {
                state.vdo_streams.insert(sid, info);
                changed = true;
            }
            changed
        }
        AppEvent::VdoStreamMetricsUpdated { stream_id, metrics } => {
            if state.vdo_metrics.get(&stream_id) == Some(&metrics) {
                false
            } else {
                state.vdo_metrics.insert(stream_id, metrics);
                true
            }
        }
        AppEvent::VdoStreamFrameAvailable {
            stream_id,
            width,
            height,
            pts_us,
        } => {
            let entry = state.vdo_frames.entry(stream_id).or_default();
            entry.width = width;
            entry.height = height;
            entry.pts_us = pts_us;
            entry.seq = entry.seq.saturating_add(1);
            true
        }
        AppEvent::VdoPasswordRequired { stream_id } => {
            let dropped = drop_watched_stream(state, &stream_id);
            let prompt_changed =
                if state.vdo_password_prompt_stream.as_deref() == Some(stream_id.as_str()) {
                    false
                } else {
                    state.vdo_password_prompt_stream = Some(stream_id);
                    true
                };
            dropped || prompt_changed
        }
        _ => unreachable!("non-VDO event routed to apply::vdo"),
    }
}
