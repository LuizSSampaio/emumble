//! Shared atomic/mutex state and worker handle for [`super::LiveLoopbackEngine`].

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use tokio::sync::Notify;

use crate::traits::{LoopbackAudioConfig, LoopbackCaptureStatus, LoopbackPcmSink};

pub(crate) struct SharedLoopbackState {
    pub(crate) config: Mutex<LoopbackAudioConfig>,
    pub(crate) status: Mutex<LoopbackCaptureStatus>,
    pub(crate) sink: Mutex<Option<Arc<dyn LoopbackPcmSink>>>,
    pub(crate) gain_bits: AtomicU32,
    pub(crate) muted: AtomicBool,
    pub(crate) native_rate_hz: AtomicU32,
    pub(crate) native_channels: AtomicU32,
    pub(crate) resampler_rebuilds: AtomicU64,
}

impl SharedLoopbackState {
    pub(crate) fn new(config: LoopbackAudioConfig) -> Self {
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

pub(crate) struct WorkerHandle {
    pub(super) stop_flag: Arc<AtomicBool>,
    pub(super) stop_notify: Arc<Notify>,
    pub(super) config_notify: Arc<Notify>,
    pub(super) join: Option<thread::JoinHandle<()>>,
}

impl WorkerHandle {
    pub(crate) fn notify_config_updated(&self) {
        self.config_notify.notify_one();
    }

    pub(crate) fn stop_and_join(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        self.stop_notify.notify_one();
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for WorkerHandle {
    fn drop(&mut self) {
        self.stop_and_join();
    }
}
