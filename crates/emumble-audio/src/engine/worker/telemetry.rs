//! Recovery step helpers and ~30 Hz / state-change snapshot publishing.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use super::super::recovery::{
    RecoveryState, RecoveryTarget, open_capture_slot, open_playback_slot, resolve_recovery_target,
};
use super::super::state::SharedEngineState;
use super::QUANTUM_10MS;
use super::dsp_loop::{DspContext, StreamSlots};
use crate::ports::AudioEngineHealth;
use crate::traits::{
    AudioCaptureStatus, AudioDirection, AudioEngineState, AudioMeterSnapshot, AudioPlaybackStatus,
    AudioStreamConfig,
};

pub(super) fn attempt_capture_recovery(
    shared: &SharedEngineState,
    slots: &mut StreamSlots,
    now: Instant,
) -> bool {
    let (Some(desired), Some(rec)) = (
        slots.desired_capture.as_mut(),
        slots.capture_recovery.as_mut(),
    ) else {
        return false;
    };
    if now < rec.next_retry_at {
        return false;
    }

    match resolve_recovery_target(shared, AudioDirection::Input, desired, rec, now) {
        RecoveryTarget::DefaultDevice => match open_capture_slot(shared, desired, None) {
            Ok(slot) => {
                slots.capture = Some(slot);
                slots.capture_recovery = None;
                true
            }
            Err(err) => {
                rec.advance(now, err.to_string());
                false
            }
        },
        RecoveryTarget::PinnedDevice(id) => match open_capture_slot(shared, desired, Some(&id)) {
            Ok(slot) => {
                slots.capture = Some(slot);
                slots.capture_recovery = None;
                true
            }
            Err(err) => {
                rec.advance(now, err.to_string());
                false
            }
        },
        RecoveryTarget::FallbackDefault { missing_id } => {
            match open_capture_slot(shared, desired, None) {
                Ok(slot) => {
                    desired.device_id = None;
                    slots.capture = Some(slot);
                    slots.capture_recovery = None;
                    slots.last_fallback_note = Some(format!(
                        "input device '{missing_id}' disconnected; fell back to system default"
                    ));
                    true
                }
                Err(err) => {
                    rec.advance(now, err.to_string());
                    false
                }
            }
        }
        RecoveryTarget::Wait => {
            rec.advance(now, "waiting for input device".to_owned());
            false
        }
    }
}

pub(super) fn attempt_playback_recovery(
    shared: &SharedEngineState,
    slots: &mut StreamSlots,
    next_playback_tick: &mut Instant,
    now: Instant,
) -> bool {
    let (Some(desired), Some(rec)) = (
        slots.desired_playback.as_mut(),
        slots.playback_recovery.as_mut(),
    ) else {
        return false;
    };
    if now < rec.next_retry_at {
        return false;
    }

    match resolve_recovery_target(shared, AudioDirection::Output, desired, rec, now) {
        RecoveryTarget::DefaultDevice => match open_playback_slot(shared, desired, None) {
            Ok(slot) => {
                slots.playback = Some(slot);
                slots.playback_recovery = None;
                *next_playback_tick = now + QUANTUM_10MS;
                true
            }
            Err(err) => {
                rec.advance(now, err.to_string());
                false
            }
        },
        RecoveryTarget::PinnedDevice(id) => match open_playback_slot(shared, desired, Some(&id)) {
            Ok(slot) => {
                slots.playback = Some(slot);
                slots.playback_recovery = None;
                *next_playback_tick = now + QUANTUM_10MS;
                true
            }
            Err(err) => {
                rec.advance(now, err.to_string());
                false
            }
        },
        RecoveryTarget::FallbackDefault { missing_id } => {
            match open_playback_slot(shared, desired, None) {
                Ok(slot) => {
                    desired.device_id = None;
                    slots.playback = Some(slot);
                    slots.playback_recovery = None;
                    *next_playback_tick = now + QUANTUM_10MS;
                    slots.last_fallback_note = Some(format!(
                        "output device '{missing_id}' disconnected; fell back to system default"
                    ));
                    true
                }
                Err(err) => {
                    rec.advance(now, err.to_string());
                    false
                }
            }
        }
        RecoveryTarget::Wait => {
            rec.advance(now, "waiting for output device".to_owned());
            false
        }
    }
}

pub(super) fn check_stream_errors(slots: &mut StreamSlots, now: Instant) -> bool {
    let mut changed = false;
    if let Some(slot) = &slots.capture
        && slot.error_notify.swap(false, Ordering::AcqRel)
    {
        let reason = slot
            .error_msg
            .try_lock()
            .ok()
            .and_then(|mut g| g.take())
            .unwrap_or_else(|| "capture stream disconnected".to_owned());
        slots.retire_capture();
        slots.capture_recovery = Some(RecoveryState::new(now, reason));
        changed = true;
    }
    if let Some(slot) = &slots.playback
        && slot.error_notify.swap(false, Ordering::AcqRel)
    {
        let reason = slot
            .error_msg
            .try_lock()
            .ok()
            .and_then(|mut g| g.take())
            .unwrap_or_else(|| "playback stream disconnected".to_owned());
        slots.retire_playback();
        slots.playback_recovery = Some(RecoveryState::new(now, reason));
        changed = true;
    }
    changed
}

pub(super) fn publish_snapshots(
    shared: &SharedEngineState,
    slots: &StreamSlots,
    dsp_ctx: &DspContext,
    notify_health: bool,
) {
    let (out_rms, out_peak, limiter_engaged) = dsp_ctx.mixer.output_levels();
    let meter = AudioMeterSnapshot {
        input_rms: dsp_ctx.last_input_rms,
        input_peak: dsp_ctx.last_input_peak,
        output_rms: out_rms,
        output_peak: out_peak,
        transmitting: dsp_ctx.last_gate.transmitting,
    };
    let mixer_snap = dsp_ctx.mixer.snapshot();
    let (cap_overruns, cap_underruns) = slots.capture_counters();
    let pb_underruns = slots.playback_underruns();

    let cap_status = AudioCaptureStatus {
        active: slots.capture.is_some(),
        device_id: slots.capture.as_ref().map(|s| s.stream.device_id.clone()),
        config: slots
            .capture
            .as_ref()
            .map(|s| s.stream.negotiated_config.clone())
            .unwrap_or_else(AudioStreamConfig::default_capture),
        ptt_active: dsp_ctx.last_gate.ptt_active,
        vad_open: dsp_ctx.last_gate.vad_open,
        transmitting: dsp_ctx.last_gate.transmitting,
        underrun_count: cap_underruns,
        overrun_count: cap_overruns,
    };
    let pb_status = AudioPlaybackStatus {
        active: slots.playback.is_some(),
        device_id: slots.playback.as_ref().map(|s| s.stream.device_id.clone()),
        config: slots
            .playback
            .as_ref()
            .map(|s| s.stream.negotiated_config.clone())
            .unwrap_or_else(AudioStreamConfig::default_playback),
        underrun_count: pb_underruns,
        limiter_engaged,
    };

    let state = shared.engine_state();
    let last_error = slots
        .capture_recovery
        .as_ref()
        .map(|r| r.last_error.clone())
        .or_else(|| {
            slots
                .playback_recovery
                .as_ref()
                .map(|r| r.last_error.clone())
        })
        .or_else(|| slots.last_fallback_note.clone());

    let health = AudioEngineHealth {
        running: matches!(
            state,
            AudioEngineState::Running | AudioEngineState::Degraded
        ),
        degraded: state == AudioEngineState::Degraded,
        active_input_device: cap_status.device_id.clone(),
        active_output_device: pb_status.device_id.clone(),
        capture_active: cap_status.active,
        playback_active: pb_status.active,
        underrun_count: pb_underruns + cap_underruns,
        overrun_count: cap_overruns,
        last_error,
    };

    *shared.meter_snapshot.lock().expect("meter lock") = meter;
    *shared.mixer_snapshot.lock().expect("mixer lock") = mixer_snap.clone();
    *shared.capture_status.lock().expect("cap lock") = cap_status;
    *shared.playback_status.lock().expect("pb lock") = pb_status;
    *shared.health_snapshot.lock().expect("health lock") = health.clone();

    if let Some(listener) = &dsp_ctx.cached_telemetry {
        listener.on_meter(meter);
        listener.on_mixer(mixer_snap);
        if notify_health {
            listener.on_health(health);
        }
    }
}

pub(super) fn park_timeout(slots: &StreamSlots, next_playback_tick: Instant) -> Duration {
    if slots.capture.is_some() {
        Duration::from_millis(2)
    } else if slots.playback.is_some() {
        next_playback_tick
            .saturating_duration_since(Instant::now())
            .clamp(Duration::from_millis(1), Duration::from_millis(10))
    } else if slots.capture_recovery.is_some() || slots.playback_recovery.is_some() {
        Duration::from_millis(15)
    } else {
        Duration::from_millis(25)
    }
}
