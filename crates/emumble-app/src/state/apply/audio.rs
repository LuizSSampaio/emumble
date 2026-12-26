//! Audio and push-to-talk [`AppEvent`] state reducer.

use emumble_core::AppEvent;

use super::AppState;

pub(super) fn apply_audio_event(state: &mut AppState, event: AppEvent) -> bool {
    match event {
        AppEvent::AudioDevicesUpdated { inputs, outputs } => {
            if state.audio_inputs == inputs && state.audio_outputs == outputs {
                false
            } else {
                state.audio_inputs = inputs;
                state.audio_outputs = outputs;
                true
            }
        }
        AppEvent::AudioMeterUpdated(meter) => {
            if state.audio_meter == meter {
                false
            } else {
                state.audio_meter = meter;
                true
            }
        }
        AppEvent::AudioMixerUpdated(mixer) => {
            let flags_changed =
                state.self_muted != mixer.self_muted || state.self_deafened != mixer.self_deafened;
            state.self_muted = mixer.self_muted;
            state.self_deafened = mixer.self_deafened;
            if state.audio_mixer.as_ref() == Some(&mixer) && !flags_changed {
                false
            } else {
                state.audio_mixer = Some(mixer);
                true
            }
        }
        AppEvent::AudioHealthUpdated(health) => {
            if state.audio_health.as_ref() == Some(&health) {
                false
            } else {
                state.audio_health = Some(health);
                true
            }
        }
        AppEvent::PttStatusChanged(status) => {
            if state.ptt_status == status {
                false
            } else {
                state.ptt_status = status;
                true
            }
        }
        _ => unreachable!("non-audio event routed to apply::audio"),
    }
}
