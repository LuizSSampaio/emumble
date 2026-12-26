//! Tests for `LiveLoopbackEngine` + `MockLoopbackHal` passthrough, gain/mute, ring pull, and rebind.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use emumble_core::error::EmumbleError;
use emumble_media::{
    ActiveLoopbackSession, LOOPBACK_CHANNELS, LOOPBACK_FRAME_SAMPLES_PER_CHANNEL,
    LOOPBACK_SAMPLE_RATE_HZ, LiveLoopbackEngine, LoopbackAudioConfig, LoopbackBackendKind,
    LoopbackCaptureProvider, LoopbackHal, LoopbackPcmSink, LoopbackSessionEvent,
    LoopbackSourceInfo, MediaError, MockLoopbackHal, RawLoopbackChunk, SystemAudioCapture,
};
use tokio::sync::mpsc;

#[derive(Clone, Debug)]
struct RecordedFrame {
    samples: Vec<f32>,
    pts_us: u64,
    is_silence: bool,
}

#[derive(Default)]
struct RecordingSink {
    frames: Mutex<Vec<RecordedFrame>>,
}

impl RecordingSink {
    fn snapshot(&self) -> Vec<RecordedFrame> {
        self.frames.lock().expect("sink lock").clone()
    }
}

impl LoopbackPcmSink for RecordingSink {
    fn on_loopback_pcm(&self, interleaved_48khz_stereo: &[f32], pts_us: u64, is_silence: bool) {
        self.frames.lock().expect("sink lock").push(RecordedFrame {
            samples: interleaved_48khz_stereo.to_vec(),
            pts_us,
            is_silence,
        });
    }
}

fn wait_until(timeout: Duration, mut pred: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if pred() {
            return true;
        }
        thread::sleep(Duration::from_millis(5));
    }
    pred()
}

fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
    (sum_sq / (samples.len() as f64)).sqrt() as f32
}

#[test]
fn passthrough_48khz_stereo_ring_pull_and_sink_delivery() {
    let hal = Arc::new(MockLoopbackHal::new());
    let engine = LiveLoopbackEngine::new(Arc::clone(&hal) as _);

    assert!(!engine.loopback_status().active);
    assert_eq!(engine.list_loopback_sources().unwrap().len(), 1);
    assert!(engine.start_loopback(Some("   ")).is_err());

    let sink = Arc::new(RecordingSink::default());
    engine.set_pcm_sink(Some(Arc::clone(&sink) as _));

    engine.start_loopback(None).unwrap();
    let status = engine.loopback_status();
    assert!(status.active);
    assert_eq!(status.sample_rate_hz, LOOPBACK_SAMPLE_RATE_HZ);
    assert_eq!(status.channels, LOOPBACK_CHANNELS);
    assert_eq!(status.device_id.as_deref(), Some("mock-loopback-default"));

    for _ in 0..4 {
        assert!(hal.push_sine_wave(48_000, 2, 10, 440.0, 0.5));
    }

    assert!(wait_until(Duration::from_secs(2), || {
        sink.snapshot().iter().filter(|f| !f.is_silence).count() >= 4
    }));

    let frames = sink.snapshot();
    let audio_frames: Vec<&RecordedFrame> = frames.iter().filter(|f| !f.is_silence).collect();
    assert!(audio_frames.len() >= 4);
    for frame in &audio_frames {
        assert_eq!(frame.samples.len(), LOOPBACK_FRAME_SAMPLES_PER_CHANNEL * 2);
        let energy = rms(&frame.samples);
        assert!(
            (0.25..=0.45).contains(&energy),
            "expected ~0.353 RMS for 0.5 amp sine, got {energy}"
        );
    }
    for win in frames.windows(2) {
        assert_eq!(win[1].pts_us, win[0].pts_us + 10_000);
    }

    let mut ring_buf = vec![0.0_f32; LOOPBACK_FRAME_SAMPLES_PER_CHANNEL * 2 * 4];
    let pulled = engine.pull_48khz_stereo(&mut ring_buf);
    assert!(pulled >= LOOPBACK_FRAME_SAMPLES_PER_CHANNEL * 2 * 4);
    assert_eq!(pulled % 2, 0);
    assert!(rms(&ring_buf[..pulled]) > 0.1);

    engine.stop_loopback().unwrap();
    assert!(!engine.loopback_status().active);
}

#[test]
fn gain_mute_controls_and_device_invalidated_rebind() {
    let hal = Arc::new(MockLoopbackHal::new());
    hal.add_source(LoopbackSourceInfo {
        id: "mock-headphones".to_owned(),
        name: "Mock Headphones".to_owned(),
        is_default: false,
        sample_rate_hz: 48_000,
        channels: 2,
        is_monitor: true,
    });
    let engine = LiveLoopbackEngine::new(Arc::clone(&hal) as _);
    assert!(engine.set_gain(2.5).is_err());
    assert!(engine.set_gain(-0.1).is_err());

    let sink = Arc::new(RecordingSink::default());
    engine.set_pcm_sink(Some(Arc::clone(&sink) as _));
    engine
        .configure_loopback(LoopbackAudioConfig {
            silence_padding: false,
            gain: 0.5,
            ..Default::default()
        })
        .unwrap();
    engine.start_loopback(None).unwrap();

    // Gain = 0.5 halves amplitude of 0.4 sine -> ~0.2 amp (~0.141 RMS).
    assert!(hal.push_sine_wave(48_000, 2, 20, 500.0, 0.4));
    assert!(wait_until(Duration::from_secs(2), || {
        sink.snapshot().iter().filter(|f| !f.is_silence).count() >= 2
    }));
    let quiet_rms = rms(&sink.snapshot().last().unwrap().samples);
    assert!(
        (0.10..=0.18).contains(&quiet_rms),
        "expected ~0.141 RMS at gain 0.5, got {quiet_rms}"
    );

    // Muting forces samples to exact zero without stopping capture count.
    engine.set_muted(true);
    let before = sink.snapshot().len();
    assert!(hal.push_sine_wave(48_000, 2, 20, 500.0, 0.4));
    assert!(wait_until(Duration::from_secs(2), || {
        sink.snapshot().len() >= before + 2
    }));
    let muted_frame = &sink.snapshot()[before];
    assert!(muted_frame.samples.iter().all(|&s| s == 0.0));

    // Unmuting + gain 1.5 boosts amplitude.
    engine.set_muted(false);
    engine.set_gain(1.5).unwrap();
    let before = sink.snapshot().len();
    assert!(hal.push_sine_wave(48_000, 2, 20, 500.0, 0.4));
    assert!(wait_until(Duration::from_secs(2), || {
        sink.snapshot().len() >= before + 2
    }));
    let boosted_rms = rms(&sink.snapshot()[before].samples);
    assert!(
        (0.35..=0.50).contains(&boosted_rms),
        "expected ~0.424 RMS at gain 1.5, got {boosted_rms}"
    );

    // DeviceInvalidated triggers transparent rebind.
    assert_eq!(hal.start_count(), 1);
    assert!(hal.simulate_device_invalidated("unplugged"));
    assert!(wait_until(Duration::from_secs(2), || hal.start_count() >= 2));

    let before = sink.snapshot().len();
    assert!(hal.push_sine_wave(48_000, 2, 10, 440.0, 0.4));
    assert!(wait_until(Duration::from_secs(2), || {
        sink.snapshot().len() > before
    }));
    engine.stop_loopback().unwrap();
}

struct DroppingHalSession;

impl ActiveLoopbackSession for DroppingHalSession {
    fn device_id(&self) -> &str {
        "dropping-device"
    }

    fn sample_rate_hz(&self) -> u32 {
        LOOPBACK_SAMPLE_RATE_HZ
    }

    fn channels(&self) -> u16 {
        LOOPBACK_CHANNELS
    }
}

struct DroppingChannelHal {
    attempts: AtomicUsize,
    live_tx: Mutex<
        Option<(
            mpsc::Sender<RawLoopbackChunk>,
            mpsc::Sender<LoopbackSessionEvent>,
        )>,
    >,
}

impl DroppingChannelHal {
    fn new() -> Self {
        Self {
            attempts: AtomicUsize::new(0),
            live_tx: Mutex::new(None),
        }
    }
}

impl LoopbackHal for DroppingChannelHal {
    fn backend_kind(&self) -> LoopbackBackendKind {
        LoopbackBackendKind::PipeWireMonitor
    }

    fn enumerate_sources(&self) -> Result<Vec<LoopbackSourceInfo>, EmumbleError> {
        Ok(vec![LoopbackSourceInfo {
            id: "dropping-device".to_owned(),
            name: "Dropping Device".to_owned(),
            is_default: true,
            sample_rate_hz: LOOPBACK_SAMPLE_RATE_HZ,
            channels: LOOPBACK_CHANNELS,
            is_monitor: true,
        }])
    }

    fn start_session(
        &self,
        _config: &LoopbackAudioConfig,
        raw_tx: mpsc::Sender<RawLoopbackChunk>,
        event_tx: mpsc::Sender<LoopbackSessionEvent>,
    ) -> Result<Box<dyn ActiveLoopbackSession>, EmumbleError> {
        let attempt = self.attempts.fetch_add(1, Ordering::AcqRel) + 1;
        match attempt {
            // Attempt 1: immediately drop raw_tx & event_tx to simulate unexpected channel close.
            1 => Ok(Box::new(DroppingHalSession)),
            // Attempt 2: transient failure so silence padding runs during backoff.
            2 => Err(MediaError::BackendUnavailable("transient rebind error".to_owned()).into()),
            // Attempt 3+: stay connected and push one 10 ms audio chunk.
            _ => {
                let frames = LOOPBACK_FRAME_SAMPLES_PER_CHANNEL;
                let samples = vec![0.25_f32; frames * usize::from(LOOPBACK_CHANNELS)];
                let _ = raw_tx.try_send(RawLoopbackChunk {
                    samples_interleaved: samples,
                    sample_rate_hz: LOOPBACK_SAMPLE_RATE_HZ,
                    channels: LOOPBACK_CHANNELS,
                    is_silent: false,
                });
                *self.live_tx.lock().expect("live_tx lock") = Some((raw_tx, event_tx));
                Ok(Box::new(DroppingHalSession))
            }
        }
    }
}

#[test]
fn closed_hal_channels_continue_silence_padding_and_rebind_cleanly() {
    let hal = Arc::new(DroppingChannelHal::new());
    let engine = LiveLoopbackEngine::new(Arc::clone(&hal) as _);
    let sink = Arc::new(RecordingSink::default());
    engine.set_pcm_sink(Some(Arc::clone(&sink) as _));

    engine.start_loopback(None).unwrap();

    assert!(wait_until(Duration::from_secs(2), || {
        let status = engine.loopback_status();
        hal.attempts.load(Ordering::Acquire) >= 3
            && status.silence_frames_emitted >= 5
            && status.captured_frames >= 1
    }));

    let frames = sink.snapshot();
    assert!(frames.iter().any(|f| f.is_silence));
    assert!(frames.iter().any(|f| !f.is_silence));
    for win in frames.windows(2) {
        assert_eq!(win[1].pts_us, win[0].pts_us + 10_000);
    }

    engine.stop_loopback().unwrap();
}
