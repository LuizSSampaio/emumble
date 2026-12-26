//! VDO.ninja signaling, discovery, metrics, and frame availability [`AppEvent`] state reducer.

use emumble_core::{AppEvent, VdoStreamStateDto};

use super::super::AppState;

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
            if streams.is_empty() {
                state.vdo_channel_streams.remove(&channel_id).is_some()
            } else if state.vdo_channel_streams.get(&channel_id) == Some(&streams) {
                false
            } else {
                state.vdo_channel_streams.insert(channel_id, streams);
                true
            }
        }
        AppEvent::VdoStreamUpdated(info) => {
            if info.state == VdoStreamStateDto::Stopped {
                state.vdo_metrics.remove(&info.stream_id);
                state.vdo_frames.remove(&info.stream_id);
            }
            let sid = info.stream_id.clone();
            if state.vdo_streams.get(&sid) == Some(&info) {
                false
            } else {
                state.vdo_streams.insert(sid, info);
                true
            }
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
            if state.vdo_password_prompt_stream.as_deref() == Some(stream_id.as_str()) {
                false
            } else {
                state.vdo_password_prompt_stream = Some(stream_id);
                true
            }
        }
        _ => unreachable!("non-VDO event routed to apply::vdo"),
    }
}
