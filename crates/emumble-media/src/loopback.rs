//! Live desktop/system audio loopback engine with `rubato 5.1` resampling and `rtrb` SPSC ring.

pub mod resampler;
mod worker;

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use emumble_core::error::EmumbleError;
use emumble_core::lock_unpoisoned;
use rtrb::{Consumer, Producer, RingBuffer};
use tokio::sync::mpsc;

use self::resampler::LoopbackResampler;
use self::worker::{LoopbackWorkerArgs, spawn_worker};
use crate::hal::LoopbackHal;
use crate::platform::session::TokioWorkerThread;
use crate::traits::{
    LOOPBACK_CHANNELS, LOOPBACK_SAMPLE_RATE_HZ, LoopbackAudioConfig, LoopbackCaptureProvider,
    LoopbackCaptureStatus, LoopbackPcmSink, LoopbackSourceInfo, MediaError, SystemAudioCapture,
    validate_loopback_gain, validate_non_empty_id,
};

/// Default SPSC ring buffer capacity: 1 second of 48 kHz stereo `f32` samples.
const LOOPBACK_RING_CAPACITY_SAMPLES: usize =
    (LOOPBACK_SAMPLE_RATE_HZ as usize) * (LOOPBACK_CHANNELS as usize);

struct SharedLoopbackState {
    config: Mutex<LoopbackAudioConfig>,
    status: Mutex<LoopbackCaptureStatus>,
    sink: Mutex<Option<Arc<dyn LoopbackPcmSink>>>,
    gain_bits: AtomicU32,
    muted: AtomicBool,
    native_rate_hz: AtomicU32,
    native_channels: AtomicU32,
    resampler_rebuilds: AtomicU64,
}

impl SharedLoopbackState {
    fn new(config: LoopbackAudioConfig) -> Self {
        let gain_bits = AtomicU32::new(config.gain.to_bits());
        let muted = AtomicBool::new(config.muted);
        let status = LoopbackCaptureStatus {
            muted: config.muted,
            gain: config.gain,
            ..LoopbackCaptureStatus::default()
        };
        Self {
            native_rate_hz: AtomicU32::new(config.sample_rate_hz),
            native_channels: AtomicU32::new(u32::from(config.channels)),
            resampler_rebuilds: AtomicU64::new(0),
            config: Mutex::new(config),
            status: Mutex::new(status),
            sink: Mutex::new(None),
            gain_bits,
            muted,
        }
    }
}

/// Producer end owned exclusively by the loopback worker thread.
struct LoopbackRingProducer {
    producer: Producer<f32>,
}

impl LoopbackRingProducer {
    fn push_interleaved(&mut self, samples: &[f32]) -> usize {
        let aligned_len = samples.len() & !1;
        if aligned_len == 0 {
            return 0;
        }
        let avail_even = self.producer.slots() & !1;
        let to_write = aligned_len.min(avail_even);
        if to_write == 0 {
            return 0;
        }
        let (written, _) = self.producer.push_partial_slice(&samples[..to_write]);
        written.len()
    }
}

/// Shared consumer handle allowing non-blocking SPSC reads from RT audio threads via `try_lock`.
#[derive(Clone)]
struct LoopbackRingConsumer {
    inner: Arc<Mutex<Consumer<f32>>>,
}

impl LoopbackRingConsumer {
    fn new_pair(capacity_samples: usize) -> (LoopbackRingProducer, Self) {
        let (producer, consumer) = RingBuffer::new(capacity_samples.max(2));
        (
            LoopbackRingProducer { producer },
            Self {
                inner: Arc::new(Mutex::new(consumer)),
            },
        )
    }

    fn reset(&self, capacity_samples: usize) -> LoopbackRingProducer {
        let (producer, consumer) = RingBuffer::new(capacity_samples.max(2));
        *lock_unpoisoned(&self.inner) = consumer;
        LoopbackRingProducer { producer }
    }

    fn pull_48khz_stereo(&self, out: &mut [f32]) -> usize {
        let max_even = out.len() & !1;
        if max_even == 0 {
            return 0;
        }
        let Ok(mut consumer) = self.inner.try_lock() else {
            return 0;
        };
        let avail_even = (consumer.slots().min(max_even)) & !1;
        if avail_even == 0 {
            return 0;
        }
        let (popped, _) = consumer.pop_partial_slice(&mut out[..avail_even]);
        popped.len()
    }
}

/// Live system/desktop audio loopback coordinator backed by a [`LoopbackHal`].
pub struct LiveLoopbackEngine {
    hal: Arc<dyn LoopbackHal>,
    shared: Arc<SharedLoopbackState>,
    ring_consumer: LoopbackRingConsumer,
    worker: Mutex<Option<TokioWorkerThread>>,
    lifecycle: Mutex<()>,
}

impl std::fmt::Debug for LiveLoopbackEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LiveLoopbackEngine")
            .field("backend", &self.hal.backend_kind())
            .field("status", &self.loopback_status())
            .finish()
    }
}

impl LiveLoopbackEngine {
    /// Creates a new lazy loopback engine around `hal`.
    ///
    /// Does not open OS audio devices or spawn threads until `start_loopback` is called.
    pub fn new(hal: Arc<dyn LoopbackHal>) -> Self {
        let (_, ring_consumer) = LoopbackRingConsumer::new_pair(LOOPBACK_RING_CAPACITY_SAMPLES);
        Self {
            hal,
            shared: Arc::new(SharedLoopbackState::new(LoopbackAudioConfig::default())),
            ring_consumer,
            worker: Mutex::new(None),
            lifecycle: Mutex::new(()),
        }
    }

    /// Returns the underlying loopback HAL.
    pub fn hal(&self) -> &Arc<dyn LoopbackHal> {
        &self.hal
    }

    /// Returns the currently tracked native HAL `(sample_rate_hz, channels)` format.
    pub fn native_format(&self) -> (u32, u16) {
        (
            self.shared.native_rate_hz.load(Ordering::Acquire),
            self.shared.native_channels.load(Ordering::Acquire) as u16,
        )
    }

    /// Returns the number of times the resampler has dynamically rebuilt due to format/device
    /// changes.
    pub fn resampler_rebuild_count(&self) -> u64 {
        self.shared.resampler_rebuilds.load(Ordering::Acquire)
    }

    fn stop_loopback_locked(&self) {
        if let Some(mut worker) = lock_unpoisoned(&self.worker).take() {
            worker.stop_and_join();
        }
        lock_unpoisoned(&self.shared.status).active = false;
    }

    fn start_with_config_locked(&self, config: LoopbackAudioConfig) -> Result<(), EmumbleError> {
        config.validate()?;
        self.stop_loopback_locked();

        let (raw_tx, raw_rx) = mpsc::channel(64);
        let (event_tx, event_rx) = mpsc::channel(16);
        let session = self.hal.start_session(&config, raw_tx, event_tx)?;

        let native_rate = session.sample_rate_hz();
        let native_channels = session.channels();
        let resolved_id = session.device_id().to_owned();
        let resampler =
            LoopbackResampler::new(native_rate, native_channels, config.frame_duration_ms)?;

        self.shared
            .native_rate_hz
            .store(native_rate, Ordering::Release);
        self.shared
            .native_channels
            .store(u32::from(native_channels), Ordering::Release);
        self.shared
            .gain_bits
            .store(config.gain.to_bits(), Ordering::Release);
        self.shared.muted.store(config.muted, Ordering::Release);

        *lock_unpoisoned(&self.shared.config) = config.clone();
        {
            let mut status = lock_unpoisoned(&self.shared.status);
            status.active = true;
            status.device_id = Some(resolved_id);
            status.sample_rate_hz = LOOPBACK_SAMPLE_RATE_HZ;
            status.channels = LOOPBACK_CHANNELS;
            status.silence_frames_emitted = 0;
            status.captured_frames = 0;
            status.muted = config.muted;
            status.gain = config.gain;
        }

        let ring_producer = self.ring_consumer.reset(LOOPBACK_RING_CAPACITY_SAMPLES);
        let handle = spawn_worker(LoopbackWorkerArgs {
            hal: Arc::clone(&self.hal),
            shared: Arc::clone(&self.shared),
            initial_session: session,
            initial_config: config,
            raw_rx,
            event_rx,
            ring_producer,
            resampler,
        })
        .map_err(|err| {
            lock_unpoisoned(&self.shared.status).active = false;
            MediaError::BackendUnavailable(format!("failed to spawn loopback worker: {err}"))
        })?;

        *lock_unpoisoned(&self.worker) = Some(handle);
        Ok(())
    }
}

impl LoopbackCaptureProvider for LiveLoopbackEngine {
    fn start_loopback(&self, device_id: Option<&str>) -> Result<(), EmumbleError> {
        if let Some(id) = device_id {
            validate_non_empty_id("device_id", id)?;
        }
        let _lifecycle = lock_unpoisoned(&self.lifecycle);
        let mut cfg = lock_unpoisoned(&self.shared.config).clone();
        cfg.device_id = device_id.map(str::to_owned);
        self.start_with_config_locked(cfg)
    }

    fn stop_loopback(&self) -> Result<(), EmumbleError> {
        let _lifecycle = lock_unpoisoned(&self.lifecycle);
        self.stop_loopback_locked();
        Ok(())
    }
}

impl SystemAudioCapture for LiveLoopbackEngine {
    fn configure_loopback(&self, config: LoopbackAudioConfig) -> Result<(), EmumbleError> {
        config.validate()?;
        let _lifecycle = lock_unpoisoned(&self.lifecycle);
        let (device_changed, was_active) = {
            let mut cfg_guard = lock_unpoisoned(&self.shared.config);
            let changed = cfg_guard.device_id != config.device_id;
            *cfg_guard = config.clone();
            let active = lock_unpoisoned(&self.shared.status).active;
            (changed, active)
        };

        self.shared
            .gain_bits
            .store(config.gain.to_bits(), Ordering::Release);
        self.shared.muted.store(config.muted, Ordering::Release);
        {
            let mut status = lock_unpoisoned(&self.shared.status);
            status.gain = config.gain;
            status.muted = config.muted;
        }

        if was_active && device_changed {
            return self.start_with_config_locked(config);
        }
        if let Some(worker) = lock_unpoisoned(&self.worker).as_ref() {
            worker.notify_config_updated();
        }
        Ok(())
    }

    fn list_loopback_sources(&self) -> Result<Vec<LoopbackSourceInfo>, EmumbleError> {
        self.hal.enumerate_sources()
    }

    fn loopback_status(&self) -> LoopbackCaptureStatus {
        lock_unpoisoned(&self.shared.status).clone()
    }

    fn set_gain(&self, gain: f32) -> Result<(), EmumbleError> {
        let normalized = validate_loopback_gain(gain)?;
        self.shared
            .gain_bits
            .store(normalized.to_bits(), Ordering::Release);
        lock_unpoisoned(&self.shared.config).gain = normalized;
        lock_unpoisoned(&self.shared.status).gain = normalized;
        Ok(())
    }

    fn set_muted(&self, muted: bool) {
        self.shared.muted.store(muted, Ordering::Release);
        lock_unpoisoned(&self.shared.config).muted = muted;
        lock_unpoisoned(&self.shared.status).muted = muted;
    }

    fn pull_48khz_stereo(&self, out: &mut [f32]) -> usize {
        self.ring_consumer.pull_48khz_stereo(out)
    }

    fn set_pcm_sink(&self, sink: Option<Arc<dyn LoopbackPcmSink>>) {
        *lock_unpoisoned(&self.shared.sink) = sink;
    }
}
