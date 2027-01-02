//! Hot-plug stream slots, error draining, and exponential-backoff disconnect recovery.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emumble_core::error::EmumbleError;

use super::SharedEngineState;
use super::dsp_loop::StreamSlots;
use super::worker::QUANTUM_10MS;
use crate::hal::{OpenedAudioStream, StreamErrorSlot};
use crate::resample::{CaptureResampler, PlaybackResampler};
use crate::ring::{AudioSpscConsumer, AudioSpscProducer, spsc_ring};
use crate::traits::{AudioDirection, AudioStreamConfig};

// LCM covering common channel counts (1..=12, 14..=16, 20, 24, 32) for frame-aligned rings.
const RING_FRAME_LCM: usize = 110_880;
const FALLBACK_GRACE_MS: u64 = 1_000;

fn aligned_ring_capacity(rate_hz: u32, channels: u16, target_ms: usize) -> usize {
    let ch = usize::from(channels.max(1));
    let min_samples = (usize::try_from(rate_hz).unwrap_or(48_000) * ch * target_ms) / 1000;
    let base = min_samples.max(RING_FRAME_LCM);
    let step = if RING_FRAME_LCM.is_multiple_of(ch) {
        RING_FRAME_LCM
    } else {
        ch * 240
    };
    base.div_ceil(step) * step
}

fn new_error_channel() -> (StreamErrorSlot, Arc<AtomicBool>) {
    (Arc::new(Mutex::new(None)), Arc::new(AtomicBool::new(false)))
}

fn aligned_scratch_len(raw_samples: usize, channels: u16) -> usize {
    let ch = usize::from(channels.max(1));
    raw_samples.max(1_024).div_ceil(ch) * ch
}

#[derive(Debug, Clone)]
pub(super) struct RecoveryState {
    pub disconnected_at: Instant,
    pub next_retry_at: Instant,
    pub backoff_ms: u64,
    pub last_error: String,
}

impl RecoveryState {
    pub(super) fn new(now: Instant, reason: String) -> Self {
        Self {
            disconnected_at: now,
            next_retry_at: now + Duration::from_millis(100),
            backoff_ms: 100,
            last_error: reason,
        }
    }

    pub(super) fn advance(&mut self, now: Instant, reason: String) {
        self.backoff_ms = match self.backoff_ms {
            0..=100 => 250,
            101..=250 => 500,
            251..=500 => 1_000,
            _ => 2_000,
        };
        self.next_retry_at = now + Duration::from_millis(self.backoff_ms);
        self.last_error = reason;
    }
}

pub(super) struct CaptureStreamSlot {
    pub stream: OpenedAudioStream,
    pub consumer: AudioSpscConsumer,
    pub resampler: CaptureResampler,
    pub error_msg: StreamErrorSlot,
    pub error_notify: Arc<AtomicBool>,
    pub scratch_hw: Vec<f32>,
}

pub(super) struct PlaybackStreamSlot {
    pub stream: OpenedAudioStream,
    pub producer: AudioSpscProducer,
    pub resampler: PlaybackResampler,
    pub error_msg: StreamErrorSlot,
    pub error_notify: Arc<AtomicBool>,
    pub scratch_hw: Vec<f32>,
}

pub(super) fn open_capture_slot(
    shared: &SharedEngineState,
    config: &AudioStreamConfig,
    target_device_id: Option<&str>,
) -> Result<CaptureStreamSlot, EmumbleError> {
    let min_cap = aligned_ring_capacity(config.sample_rate_hz, config.channels, 160);
    let (producer, consumer) = spsc_ring(min_cap)?;
    let (error_msg, error_notify) = new_error_channel();
    let stream = shared.hal.open_input_stream(
        target_device_id,
        config,
        producer,
        Arc::clone(&error_msg),
        Arc::clone(&error_notify),
    )?;
    let neg = &stream.negotiated_config;
    let resampler = CaptureResampler::new(neg.sample_rate_hz, neg.channels)?;
    let ch = usize::from(neg.channels.max(1));
    let raw_scratch = (usize::try_from(neg.sample_rate_hz).unwrap_or(48_000) * ch * 20) / 1000;
    let scratch_len = aligned_scratch_len(raw_scratch, neg.channels);
    Ok(CaptureStreamSlot {
        stream,
        consumer,
        resampler,
        error_msg,
        error_notify,
        scratch_hw: vec![0.0; scratch_len],
    })
}

pub(super) fn open_playback_slot(
    shared: &SharedEngineState,
    config: &AudioStreamConfig,
    target_device_id: Option<&str>,
) -> Result<PlaybackStreamSlot, EmumbleError> {
    let min_cap = aligned_ring_capacity(config.sample_rate_hz, config.channels, 120);
    let (producer, consumer) = spsc_ring(min_cap)?;
    let (error_msg, error_notify) = new_error_channel();
    let stream = shared.hal.open_output_stream(
        target_device_id,
        config,
        consumer,
        Arc::clone(&error_msg),
        Arc::clone(&error_notify),
    )?;
    let neg = &stream.negotiated_config;
    let resampler = PlaybackResampler::new(neg.sample_rate_hz, neg.channels)?;
    let scratch_len = aligned_scratch_len(resampler.max_output_samples(), neg.channels);
    Ok(PlaybackStreamSlot {
        stream,
        producer,
        resampler,
        error_msg,
        error_notify,
        scratch_hw: vec![0.0; scratch_len],
    })
}

enum RecoveryTarget {
    DefaultDevice,
    PinnedDevice(String),
    FallbackDefault { missing_id: String },
    Wait,
}

fn resolve_recovery_target(
    shared: &SharedEngineState,
    direction: AudioDirection,
    desired: &AudioStreamConfig,
    recovery: &RecoveryState,
    now: Instant,
) -> RecoveryTarget {
    let Some(pinned_id) = desired.device_id.as_deref() else {
        return RecoveryTarget::DefaultDevice;
    };
    let Ok(devices) = shared.hal.enumerate_devices(direction) else {
        return RecoveryTarget::Wait;
    };
    if devices.iter().any(|d| d.id == pinned_id) {
        return RecoveryTarget::PinnedDevice(pinned_id.to_owned());
    }
    if shared
        .fallback_to_default_on_disconnect
        .load(Ordering::Acquire)
        && now.duration_since(recovery.disconnected_at) >= Duration::from_millis(FALLBACK_GRACE_MS)
        && !devices.is_empty()
    {
        return RecoveryTarget::FallbackDefault {
            missing_id: pinned_id.to_owned(),
        };
    }
    RecoveryTarget::Wait
}

struct RecoverySlot<'a, S> {
    desired: &'a mut Option<AudioStreamConfig>,
    slot: &'a mut Option<S>,
    recovery: &'a mut Option<RecoveryState>,
    fallback_note: &'a mut Option<String>,
}

fn attempt_stream_recovery<S>(
    shared: &SharedEngineState,
    direction: AudioDirection,
    label: &str,
    target: RecoverySlot<'_, S>,
    now: Instant,
    open_fn: impl FnOnce(
        &SharedEngineState,
        &AudioStreamConfig,
        Option<&str>,
    ) -> Result<S, EmumbleError>,
) -> bool {
    let (Some(desired), Some(rec)) = (target.desired.as_mut(), target.recovery.as_mut()) else {
        return false;
    };
    if now < rec.next_retry_at {
        return false;
    }

    let (target_id, fallback_msg) =
        match resolve_recovery_target(shared, direction, desired, rec, now) {
            RecoveryTarget::DefaultDevice => (None, None),
            RecoveryTarget::PinnedDevice(id) => (Some(id), None),
            RecoveryTarget::FallbackDefault { missing_id } => (
                None,
                Some(format!(
                    "{label} device '{missing_id}' disconnected; fell back to system default"
                )),
            ),
            RecoveryTarget::Wait => {
                rec.advance(now, format!("waiting for {label} device"));
                return false;
            }
        };

    match open_fn(shared, desired, target_id.as_deref()) {
        Ok(slot) => {
            if let Some(note) = fallback_msg {
                desired.device_id = None;
                *target.fallback_note = Some(note);
            }
            *target.slot = Some(slot);
            *target.recovery = None;
            true
        }
        Err(err) => {
            rec.advance(now, err.to_string());
            false
        }
    }
}

pub(super) fn attempt_recovery(
    shared: &SharedEngineState,
    slots: &mut StreamSlots,
    next_playback_tick: &mut Instant,
    now: Instant,
) -> bool {
    let cap_recovered = attempt_stream_recovery(
        shared,
        AudioDirection::Input,
        "input",
        RecoverySlot {
            desired: &mut slots.desired_capture,
            slot: &mut slots.capture,
            recovery: &mut slots.capture_recovery,
            fallback_note: &mut slots.last_fallback_note,
        },
        now,
        open_capture_slot,
    );
    let pb_recovered = attempt_stream_recovery(
        shared,
        AudioDirection::Output,
        "output",
        RecoverySlot {
            desired: &mut slots.desired_playback,
            slot: &mut slots.playback,
            recovery: &mut slots.playback_recovery,
            fallback_note: &mut slots.last_fallback_note,
        },
        now,
        open_playback_slot,
    );
    if pb_recovered {
        *next_playback_tick = now + QUANTUM_10MS;
    }
    cap_recovered || pb_recovered
}

fn take_stream_error(
    error_notify: &AtomicBool,
    error_msg: &StreamErrorSlot,
    fallback: &str,
) -> Option<String> {
    if !error_notify.swap(false, Ordering::AcqRel) {
        return None;
    }
    Some(
        error_msg
            .try_lock()
            .ok()
            .and_then(|mut g| g.take())
            .map_or_else(|| fallback.to_owned(), str::to_owned),
    )
}

pub(super) fn check_stream_errors(slots: &mut StreamSlots, now: Instant) -> bool {
    let mut changed = false;
    if let Some(reason) = slots.capture.as_ref().and_then(|s| {
        take_stream_error(&s.error_notify, &s.error_msg, "capture stream disconnected")
    }) {
        slots.retire_capture();
        slots.capture_recovery = Some(RecoveryState::new(now, reason));
        changed = true;
    }
    if let Some(reason) = slots.playback.as_ref().and_then(|s| {
        take_stream_error(
            &s.error_notify,
            &s.error_msg,
            "playback stream disconnected",
        )
    }) {
        slots.retire_playback();
        slots.playback_recovery = Some(RecoveryState::new(now, reason));
        changed = true;
    }
    changed
}
