//! Shared test fixtures for `LiveAudioEngine` & `MockAudioHal` tests.

use std::f32::consts::TAU;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use emumble_core::error::EmumbleError;
use emumble_core::ids::UserKey;

use crate::ports::{
    AudioEngineHealth, AudioTelemetryListener, AuxiliaryAudioTrack, SpeakerAudioFrame,
    VoiceCaptureSink, VoicePlaybackSource,
};
use crate::{AudioMeterSnapshot, AudioMixerSnapshot, INTERNAL_FRAME_SAMPLES_MONO};

pub(super) struct TestCaptureSink {
    frames: Mutex<Vec<(Vec<f32>, bool)>>,
}

impl TestCaptureSink {
    pub(super) fn new() -> Self {
        Self {
            frames: Mutex::new(Vec::new()),
        }
    }

    pub(super) fn take(&self) -> Vec<(Vec<f32>, bool)> {
        std::mem::take(&mut self.frames.lock().expect("sink"))
    }
}

impl VoiceCaptureSink for TestCaptureSink {
    fn push_capture_frame(
        &self,
        pcm_48khz_mono: &[f32],
        transmitting: bool,
    ) -> Result<(), EmumbleError> {
        self.frames
            .lock()
            .expect("sink")
            .push((pcm_48khz_mono.to_vec(), transmitting));
        Ok(())
    }
}

pub(super) struct TonePlaybackSource {
    user: UserKey,
    freq_hz: f32,
    amplitude: f32,
    phase: Mutex<f64>,
}

impl TonePlaybackSource {
    pub(super) fn new(name: &str, freq_hz: f32, amplitude: f32) -> Self {
        Self {
            user: UserKey::name(name).expect("valid user"),
            freq_hz,
            amplitude,
            phase: Mutex::new(0.0),
        }
    }
}

impl VoicePlaybackSource for TonePlaybackSource {
    fn pull_frames(&self, out: &mut Vec<SpeakerAudioFrame>, _now: Instant) {
        let mut phase = self.phase.lock().expect("phase");
        let step = (std::f64::consts::TAU * f64::from(self.freq_hz)) / 48_000.0;
        let mut pcm = Vec::with_capacity(INTERNAL_FRAME_SAMPLES_MONO);
        for _ in 0..INTERNAL_FRAME_SAMPLES_MONO {
            pcm.push(((*phase).sin() as f32) * self.amplitude);
            *phase = (*phase + step) % std::f64::consts::TAU;
        }
        out.push(SpeakerAudioFrame {
            user: self.user.clone(),
            session_id: 1,
            pcm_48khz: pcm,
            channels: 1,
        });
    }
}

pub(super) struct SineAuxTrack {
    id: &'static str,
    phase: Mutex<f64>,
}

impl SineAuxTrack {
    pub(super) fn new(id: &'static str) -> Self {
        Self {
            id,
            phase: Mutex::new(0.0),
        }
    }
}

impl AuxiliaryAudioTrack for SineAuxTrack {
    fn track_id(&self) -> &str {
        self.id
    }

    fn gain(&self) -> f32 {
        0.5
    }

    fn is_muted(&self) -> bool {
        false
    }

    fn pull_48khz_stereo(&self, out_interleaved: &mut [f32]) -> usize {
        let mut phase = self.phase.lock().expect("aux phase");
        let step = (TAU as f64 * 660.0) / 48_000.0;
        for frame in out_interleaved.as_chunks_mut::<2>().0 {
            let v = ((*phase).sin() as f32) * 0.4;
            frame[0] = v;
            frame[1] = v;
            *phase = (*phase + step) % TAU as f64;
        }
        out_interleaved.len()
    }
}

#[derive(Default)]
pub(super) struct RecordingTelemetry {
    pub meter_count: AtomicUsize,
    pub mixer_count: AtomicUsize,
    pub health_events: Mutex<Vec<AudioEngineHealth>>,
}

impl AudioTelemetryListener for RecordingTelemetry {
    fn on_meter(&self, _meter: AudioMeterSnapshot) {
        self.meter_count.fetch_add(1, Ordering::Relaxed);
    }

    fn on_mixer(&self, _mixer: AudioMixerSnapshot) {
        self.mixer_count.fetch_add(1, Ordering::Relaxed);
    }

    fn on_health(&self, status: AudioEngineHealth) {
        self.health_events.lock().expect("health").push(status);
    }
}

pub(super) fn wait_until(timeout: Duration, mut cond: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if cond() {
            return true;
        }
        thread::sleep(Duration::from_millis(10));
    }
    cond()
}
