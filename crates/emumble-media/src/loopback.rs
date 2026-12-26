//! Live desktop/system audio loopback engine with `rubato 5.1` resampling and `rtrb` SPSC ring.

pub mod resampler;

mod channel_mix;
mod engine;
mod ring;
mod state;
mod worker;

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use emumble_core::error::EmumbleError;
use tokio::sync::mpsc;

use self::engine::LoopbackWorkerArgs;
use self::resampler::LoopbackResampler;
use self::ring::{LOOPBACK_RING_CAPACITY_SAMPLES, LoopbackRingConsumer};
use self::state::{SharedLoopbackState, WorkerHandle};
use self::worker::spawn_worker;
use crate::hal::LoopbackHal;
use crate::traits::{
    LOOPBACK_CHANNELS, LOOPBACK_SAMPLE_RATE_HZ, LoopbackAudioConfig, LoopbackCaptureProvider,
    LoopbackCaptureStatus, LoopbackPcmSink, LoopbackSourceInfo, MediaError, SystemAudioCapture,
    validate_loopback_gain, validate_non_empty_id,
};

/// Live system/desktop audio loopback coordinator backed by a [`LoopbackHal`].
pub struct LiveLoopbackEngine {
    hal: Arc<dyn LoopbackHal>,
    shared: Arc<SharedLoopbackState>,
    ring_consumer: LoopbackRingConsumer,
    worker: Mutex<Option<WorkerHandle>>,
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
        let mut handle = self.worker.lock().expect("loopback worker lock").take();
        if let Some(ref mut worker) = handle {
            worker.stop_and_join();
        }
        if let Ok(mut status) = self.shared.status.lock() {
            status.active = false;
        }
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

        if let Ok(mut cfg_guard) = self.shared.config.lock() {
            *cfg_guard = config.clone();
        }
        if let Ok(mut status) = self.shared.status.lock() {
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
            if let Ok(mut status) = self.shared.status.lock() {
                status.active = false;
            }
            MediaError::BackendUnavailable(format!("failed to spawn loopback worker: {err}"))
        })?;

        let mut worker_guard = self.worker.lock().expect("loopback worker lock");
        *worker_guard = Some(handle);
        Ok(())
    }
}

impl LoopbackCaptureProvider for LiveLoopbackEngine {
    fn start_loopback(&self, device_id: Option<&str>) -> Result<(), EmumbleError> {
        if let Some(id) = device_id {
            validate_non_empty_id("device_id", id)?;
        }
        let _lifecycle = self.lifecycle.lock().expect("loopback lifecycle lock");
        let mut cfg = self
            .shared
            .config
            .lock()
            .expect("loopback config lock")
            .clone();
        cfg.device_id = device_id.map(str::to_owned);
        self.start_with_config_locked(cfg)
    }

    fn stop_loopback(&self) -> Result<(), EmumbleError> {
        let _lifecycle = self.lifecycle.lock().expect("loopback lifecycle lock");
        self.stop_loopback_locked();
        Ok(())
    }
}

impl SystemAudioCapture for LiveLoopbackEngine {
    fn configure_loopback(&self, config: LoopbackAudioConfig) -> Result<(), EmumbleError> {
        config.validate()?;
        let _lifecycle = self.lifecycle.lock().expect("loopback lifecycle lock");
        let (device_changed, was_active) = {
            let mut cfg_guard = self.shared.config.lock().expect("loopback config lock");
            let changed = cfg_guard.device_id != config.device_id;
            *cfg_guard = config.clone();
            let active = self.shared.status.lock().map(|s| s.active).unwrap_or(false);
            (changed, active)
        };

        self.shared
            .gain_bits
            .store(config.gain.to_bits(), Ordering::Release);
        self.shared.muted.store(config.muted, Ordering::Release);
        if let Ok(mut status) = self.shared.status.lock() {
            status.gain = config.gain;
            status.muted = config.muted;
        }

        if was_active && device_changed {
            return self.start_with_config_locked(config);
        }
        if let Ok(guard) = self.worker.lock()
            && let Some(worker) = guard.as_ref()
        {
            worker.notify_config_updated();
        }
        Ok(())
    }

    fn list_loopback_sources(&self) -> Result<Vec<LoopbackSourceInfo>, EmumbleError> {
        self.hal.enumerate_sources()
    }

    fn loopback_status(&self) -> LoopbackCaptureStatus {
        self.shared
            .status
            .lock()
            .expect("loopback status lock")
            .clone()
    }

    fn set_gain(&self, gain: f32) -> Result<(), EmumbleError> {
        let normalized = validate_loopback_gain(gain)?;
        self.shared
            .gain_bits
            .store(normalized.to_bits(), Ordering::Release);
        if let Ok(mut cfg) = self.shared.config.lock() {
            cfg.gain = normalized;
        }
        if let Ok(mut status) = self.shared.status.lock() {
            status.gain = normalized;
        }
        Ok(())
    }

    fn set_muted(&self, muted: bool) {
        self.shared.muted.store(muted, Ordering::Release);
        if let Ok(mut cfg) = self.shared.config.lock() {
            cfg.muted = muted;
        }
        if let Ok(mut status) = self.shared.status.lock() {
            status.muted = muted;
        }
    }

    fn pull_48khz_stereo(&self, out: &mut [f32]) -> usize {
        self.ring_consumer.pull_48khz_stereo(out)
    }

    fn set_pcm_sink(&self, sink: Option<Arc<dyn LoopbackPcmSink>>) {
        if let Ok(mut guard) = self.shared.sink.lock() {
            *guard = sink;
        }
    }
}
