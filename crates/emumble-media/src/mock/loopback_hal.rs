//! Deterministic in-memory [`LoopbackHal`] for headless tests.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use emumble_core::error::EmumbleError;
use emumble_core::lock_unpoisoned;
use tokio::sync::mpsc;

use crate::hal::{ActiveLoopbackSession, LoopbackHal, LoopbackSessionEvent, RawLoopbackChunk};
use crate::platform::LoopbackBackendKind;
use crate::traits::{
    LOOPBACK_CHANNELS, LOOPBACK_SAMPLE_RATE_HZ, LoopbackAudioConfig, LoopbackSourceInfo,
    MediaError, validate_non_empty_id,
};

#[derive(Debug)]
struct ActiveLoopbackSlot {
    device_id: String,
    raw_tx: mpsc::Sender<RawLoopbackChunk>,
    event_tx: mpsc::Sender<LoopbackSessionEvent>,
    closed: Arc<AtomicBool>,
}

#[derive(Debug)]
struct LoopbackMockState {
    sources: Vec<LoopbackSourceInfo>,
    pending_chunks: VecDeque<RawLoopbackChunk>,
    active: Option<ActiveLoopbackSlot>,
    fail_next_starts: usize,
    start_count: usize,
    last_config: Option<LoopbackAudioConfig>,
}

impl LoopbackMockState {
    fn with_default_sources() -> Self {
        Self {
            sources: vec![LoopbackSourceInfo {
                id: "mock-loopback-default".to_owned(),
                name: "Mock System Output Monitor".to_owned(),
                is_default: true,
                sample_rate_hz: LOOPBACK_SAMPLE_RATE_HZ,
                channels: LOOPBACK_CHANNELS,
                is_monitor: true,
            }],
            pending_chunks: VecDeque::new(),
            active: None,
            fail_next_starts: 0,
            start_count: 0,
            last_config: None,
        }
    }
}

/// Deterministic in-memory [`LoopbackHal`] for headless tests.
#[derive(Debug, Clone)]
pub struct MockLoopbackHal {
    inner: Arc<Mutex<LoopbackMockState>>,
}

impl Default for MockLoopbackHal {
    fn default() -> Self {
        Self::new()
    }
}

impl MockLoopbackHal {
    /// Creates a mock loopback HAL with a default 48 kHz stereo monitor source.
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(LoopbackMockState::with_default_sources())),
        }
    }

    /// Creates a mock loopback HAL with zero sources.
    pub fn empty() -> Self {
        let mut state = LoopbackMockState::with_default_sources();
        state.sources.clear();
        Self {
            inner: Arc::new(Mutex::new(state)),
        }
    }

    /// Adds or replaces a loopback source in the mock catalog.
    pub fn add_source(&self, mut source: LoopbackSourceInfo) {
        let mut guard = lock_unpoisoned(&self.inner);
        if source.is_default {
            for dev in &mut guard.sources {
                dev.is_default = false;
            }
        } else if !guard.sources.iter().any(|s| s.is_default) {
            source.is_default = true;
        }
        guard.sources.retain(|s| s.id != source.id);
        guard.sources.push(source);
    }

    /// Pushes a raw audio chunk to the active session, or queues it for the next session.
    pub fn push_raw_chunk(&self, chunk: RawLoopbackChunk) -> bool {
        let mut guard = lock_unpoisoned(&self.inner);
        if let Some(session) = &guard.active
            && !session.closed.load(Ordering::Acquire)
        {
            return session.raw_tx.try_send(chunk).is_ok();
        }
        guard.pending_chunks.push_back(chunk);
        true
    }

    /// Pushes a deterministic interleaved sine wave chunk at the specified native format.
    pub fn push_sine_wave(
        &self,
        sample_rate_hz: u32,
        channels: u16,
        duration_ms: u32,
        freq_hz: f32,
        amplitude: f32,
    ) -> bool {
        let frames = ((u64::from(sample_rate_hz) * u64::from(duration_ms)) / 1000).max(1) as usize;
        let ch = usize::from(channels.max(1));
        let mut samples = Vec::with_capacity(frames * ch);
        for frame_idx in 0..frames {
            let t = frame_idx as f64 / f64::from(sample_rate_hz.max(1));
            let val =
                (2.0 * std::f64::consts::PI * f64::from(freq_hz) * t).sin() as f32 * amplitude;
            for _ in 0..ch {
                samples.push(val);
            }
        }
        self.push_raw_chunk(RawLoopbackChunk {
            samples_interleaved: samples,
            sample_rate_hz,
            channels,
            is_silent: false,
        })
    }

    /// Simulates a default render/monitor device switch with potentially new sample rate/channels.
    pub fn simulate_default_device_switch(&self, new_default: LoopbackSourceInfo) -> bool {
        let mut guard = lock_unpoisoned(&self.inner);
        for dev in &mut guard.sources {
            dev.is_default = false;
        }
        guard.sources.retain(|s| s.id != new_default.id);
        let mut updated = new_default;
        updated.is_default = true;
        let event = LoopbackSessionEvent::DefaultDeviceChanged {
            device_id: updated.id.clone(),
            sample_rate_hz: updated.sample_rate_hz,
            channels: updated.channels,
        };
        guard.sources.push(updated);
        guard
            .active
            .as_ref()
            .is_some_and(|session| session.event_tx.try_send(event).is_ok())
    }

    /// Emits a `DeviceInvalidated` event on the active session.
    pub fn simulate_device_invalidated(&self, reason: impl Into<String>) -> bool {
        let guard = lock_unpoisoned(&self.inner);
        if let Some(session) = &guard.active {
            session.closed.store(true, Ordering::Release);
            session
                .event_tx
                .try_send(LoopbackSessionEvent::DeviceInvalidated {
                    reason: reason.into(),
                })
                .is_ok()
        } else {
            false
        }
    }

    /// Pushes a silent chunk representing a quiet/silent buffer from the OS.
    pub fn simulate_silence_gap(
        &self,
        sample_rate_hz: u32,
        channels: u16,
        duration_ms: u32,
    ) -> bool {
        let frames = ((u64::from(sample_rate_hz) * u64::from(duration_ms)) / 1000).max(1) as usize;
        let samples = vec![0.0; frames * usize::from(channels.max(1))];
        self.push_raw_chunk(RawLoopbackChunk {
            samples_interleaved: samples,
            sample_rate_hz,
            channels,
            is_silent: true,
        })
    }

    /// Causes the next `count` `start_session` calls to fail with `BackendUnavailable`.
    pub fn set_fail_next_start(&self, count: usize) {
        lock_unpoisoned(&self.inner).fail_next_starts = count;
    }

    /// Returns the number of successful `start_session` calls.
    pub fn start_count(&self) -> usize {
        lock_unpoisoned(&self.inner).start_count
    }

    /// Returns the active session's `device_id`, if any.
    pub fn active_device_id(&self) -> Option<String> {
        lock_unpoisoned(&self.inner)
            .active
            .as_ref()
            .filter(|s| !s.closed.load(Ordering::Acquire))
            .map(|s| s.device_id.clone())
    }

    /// Returns the configuration passed to the most recent `start_session`.
    pub fn last_config(&self) -> Option<LoopbackAudioConfig> {
        lock_unpoisoned(&self.inner).last_config.clone()
    }
}

struct MockLoopbackSession {
    device_id: String,
    sample_rate_hz: u32,
    channels: u16,
    closed: Arc<AtomicBool>,
    state: Arc<Mutex<LoopbackMockState>>,
}

impl ActiveLoopbackSession for MockLoopbackSession {
    fn device_id(&self) -> &str {
        &self.device_id
    }

    fn sample_rate_hz(&self) -> u32 {
        self.sample_rate_hz
    }

    fn channels(&self) -> u16 {
        self.channels
    }
}

impl Drop for MockLoopbackSession {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Release);
        let mut guard = lock_unpoisoned(&self.state);
        if guard
            .active
            .as_ref()
            .is_some_and(|a| Arc::ptr_eq(&a.closed, &self.closed))
        {
            guard.active = None;
        }
    }
}

impl LoopbackHal for MockLoopbackHal {
    fn backend_kind(&self) -> LoopbackBackendKind {
        LoopbackBackendKind::PipeWireMonitor
    }

    fn enumerate_sources(&self) -> Result<Vec<LoopbackSourceInfo>, EmumbleError> {
        Ok(lock_unpoisoned(&self.inner).sources.clone())
    }

    fn start_session(
        &self,
        config: &LoopbackAudioConfig,
        raw_tx: mpsc::Sender<RawLoopbackChunk>,
        event_tx: mpsc::Sender<LoopbackSessionEvent>,
    ) -> Result<Box<dyn ActiveLoopbackSession>, EmumbleError> {
        config.validate()?;
        let mut guard = lock_unpoisoned(&self.inner);
        if guard.fail_next_starts > 0 {
            guard.fail_next_starts -= 1;
            return Err(
                MediaError::BackendUnavailable("mock loopback start failure".to_owned()).into(),
            );
        }
        let source = match config.device_id.as_deref() {
            None => guard
                .sources
                .iter()
                .find(|s| s.is_default)
                .or_else(|| guard.sources.first())
                .cloned()
                .ok_or_else(|| {
                    MediaError::SourceNotFound("no mock loopback source available".to_owned())
                })?,
            Some(id) => {
                validate_non_empty_id("device_id", id)?;
                guard
                    .sources
                    .iter()
                    .find(|s| s.id == id)
                    .cloned()
                    .ok_or_else(|| MediaError::SourceNotFound(id.to_owned()))?
            }
        };
        guard.start_count += 1;
        guard.last_config = Some(config.clone());
        let closed = Arc::new(AtomicBool::new(false));
        guard.active = Some(ActiveLoopbackSlot {
            device_id: source.id.clone(),
            raw_tx: raw_tx.clone(),
            event_tx,
            closed: Arc::clone(&closed),
        });
        while let Some(chunk) = guard.pending_chunks.pop_front() {
            if raw_tx.try_send(chunk).is_err() {
                break;
            }
        }
        Ok(Box::new(MockLoopbackSession {
            device_id: source.id,
            sample_rate_hz: source.sample_rate_hz,
            channels: source.channels,
            closed,
            state: Arc::clone(&self.inner),
        }))
    }
}
