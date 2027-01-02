//! Headless mock Audio HAL for deterministic CI testing without physical audio hardware.

mod pump;

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use emumble_core::error::EmumbleError;
use emumble_core::lock_unpoisoned;

use self::pump::{spawn_input_pump, spawn_output_pump};
use crate::hal::{ActiveAudioStream, AudioHal, OpenedAudioStream, StreamErrorSlot};
use crate::ring::{AudioSpscConsumer, AudioSpscProducer};
use crate::traits::{
    AudioDeviceInfo, AudioDirection, AudioError, AudioStreamConfig, INTERNAL_SAMPLE_RATE_HZ,
    SampleFormat, validate_device_id,
};

#[derive(Debug, Clone)]
struct EchoCoupling {
    gain: f32,
    mono_delay_line: VecDeque<f32>,
}

#[derive(Debug, Clone)]
struct ToneGenerator {
    freq_hz: f32,
    amplitude: f32,
    phase_rad: f64,
}

#[derive(Debug)]
struct ActiveStreamNotifier {
    stop: Arc<AtomicBool>,
    errors: StreamErrorSlot,
    notify: Arc<AtomicBool>,
    device_id: String,
}

#[derive(Debug)]
struct MockInner {
    devices: Vec<AudioDeviceInfo>,
    mic_queue: VecDeque<f32>,
    mic_tone: Option<ToneGenerator>,
    speaker_captured: Vec<f32>,
    echo: Option<EchoCoupling>,
    active_input: Option<ActiveStreamNotifier>,
    active_output: Option<ActiveStreamNotifier>,
    fail_next_input_opens: usize,
    fail_next_output_opens: usize,
    input_open_count: usize,
    output_open_count: usize,
}

impl MockInner {
    fn with_default_devices() -> Self {
        Self {
            devices: vec![
                AudioDeviceInfo {
                    id: "mock-input-default".to_owned(),
                    name: "Mock Microphone".to_owned(),
                    direction: AudioDirection::Input,
                    is_default: true,
                    sample_rate_hz: INTERNAL_SAMPLE_RATE_HZ,
                    channels: 1,
                },
                AudioDeviceInfo {
                    id: "mock-output-default".to_owned(),
                    name: "Mock Speakers".to_owned(),
                    direction: AudioDirection::Output,
                    is_default: true,
                    sample_rate_hz: INTERNAL_SAMPLE_RATE_HZ,
                    channels: 2,
                },
            ],
            mic_queue: VecDeque::new(),
            mic_tone: None,
            speaker_captured: Vec::new(),
            echo: None,
            active_input: None,
            active_output: None,
            fail_next_input_opens: 0,
            fail_next_output_opens: 0,
            input_open_count: 0,
            output_open_count: 0,
        }
    }

    fn resolve_device(
        &self,
        direction: AudioDirection,
        device_id: Option<&str>,
    ) -> Result<AudioDeviceInfo, EmumbleError> {
        match device_id {
            None => self
                .devices
                .iter()
                .find(|d| d.direction == direction && d.is_default)
                .or_else(|| self.devices.iter().find(|d| d.direction == direction))
                .cloned()
                .ok_or_else(|| {
                    AudioError::DeviceNotFound(format!("no mock {direction:?} device")).into()
                }),
            Some(id) => {
                validate_device_id(id)?;
                self.devices
                    .iter()
                    .find(|d| d.direction == direction && d.id == id)
                    .cloned()
                    .ok_or_else(|| {
                        AudioError::DeviceNotFound(format!("mock {direction:?} '{id}' not found"))
                            .into()
                    })
            }
        }
    }

    fn prepare_stream_open(
        &mut self,
        direction: AudioDirection,
        device_id: Option<&str>,
        errors: StreamErrorSlot,
        notify: Arc<AtomicBool>,
    ) -> Result<(AudioDeviceInfo, AudioStreamConfig, Arc<AtomicBool>), EmumbleError> {
        let (fail_count, fail_msg) = match direction {
            AudioDirection::Input => (&mut self.fail_next_input_opens, "mock input open failure"),
            AudioDirection::Output => {
                (&mut self.fail_next_output_opens, "mock output open failure")
            }
        };
        if *fail_count > 0 {
            *fail_count -= 1;
            return Err(AudioError::BackendUnavailable(fail_msg.to_owned()).into());
        }
        let dev = self.resolve_device(direction, device_id)?;
        let frames_10ms = (u64::from(dev.sample_rate_hz) * 10).div_ceil(1000).max(1) as u32;
        let negotiated = AudioStreamConfig {
            device_id: Some(dev.id.clone()),
            sample_rate_hz: dev.sample_rate_hz,
            channels: dev.channels,
            buffer_frames: frames_10ms,
            sample_format: SampleFormat::F32,
        };
        let (open_count, slot) = match direction {
            AudioDirection::Input => (&mut self.input_open_count, &mut self.active_input),
            AudioDirection::Output => (&mut self.output_open_count, &mut self.active_output),
        };
        *open_count += 1;
        let stop = Arc::new(AtomicBool::new(false));
        *slot = Some(ActiveStreamNotifier {
            stop: Arc::clone(&stop),
            errors,
            notify,
            device_id: dev.id.clone(),
        });
        Ok((dev, negotiated, stop))
    }
}

struct MockActiveStream {
    stop: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl ActiveAudioStream for MockActiveStream {}

impl Drop for MockActiveStream {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

/// Deterministic in-memory [`AudioHal`] for headless unit, integration, and E2E tests.
#[derive(Debug, Clone)]
pub struct MockAudioHal {
    inner: Arc<Mutex<MockInner>>,
}

impl Default for MockAudioHal {
    fn default() -> Self {
        Self::new()
    }
}

impl MockAudioHal {
    /// Creates a `MockAudioHal` pre-populated with default 48 kHz mono mic and stereo speaker.
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(MockInner::with_default_devices())),
        }
    }

    /// Creates a `MockAudioHal` with zero devices (useful for missing-hardware tests).
    pub fn empty() -> Self {
        let mut inner = MockInner::with_default_devices();
        inner.devices.clear();
        Self {
            inner: Arc::new(Mutex::new(inner)),
        }
    }

    /// Adds or replaces a device in the mock catalog.
    pub fn add_device(&self, mut info: AudioDeviceInfo) {
        let mut guard = lock_unpoisoned(&self.inner);
        if info.is_default {
            for dev in &mut guard.devices {
                if dev.direction == info.direction {
                    dev.is_default = false;
                }
            }
        } else if !guard
            .devices
            .iter()
            .any(|d| d.direction == info.direction && d.is_default)
        {
            info.is_default = true;
        }
        guard
            .devices
            .retain(|d| !(d.id == info.id && d.direction == info.direction));
        guard.devices.push(info);
    }

    /// Removes a device by ID, promoting the next remaining device of that direction to default.
    pub fn remove_device(&self, device_id: &str) -> bool {
        let mut guard = lock_unpoisoned(&self.inner);
        let before = guard.devices.len();
        guard.devices.retain(|d| d.id != device_id);
        for dir in [AudioDirection::Input, AudioDirection::Output] {
            if !guard
                .devices
                .iter()
                .any(|d| d.direction == dir && d.is_default)
                && let Some(first) = guard.devices.iter_mut().find(|d| d.direction == dir)
            {
                first.is_default = true;
            }
        }
        guard.devices.len() < before
    }

    /// Switches the default device for `direction` to `device_id`.
    pub fn set_default_device(
        &self,
        direction: AudioDirection,
        device_id: &str,
    ) -> Result<(), AudioError> {
        let mut guard = lock_unpoisoned(&self.inner);
        if !guard
            .devices
            .iter()
            .any(|d| d.direction == direction && d.id == device_id)
        {
            return Err(AudioError::DeviceNotFound(device_id.to_owned()));
        }
        for dev in &mut guard.devices {
            if dev.direction == direction {
                dev.is_default = dev.id == device_id;
            }
        }
        Ok(())
    }

    /// Queues raw interleaved samples (at the active input device rate/channels) for mic capture.
    pub fn push_mic_samples(&self, interleaved: &[f32]) {
        lock_unpoisoned(&self.inner)
            .mic_queue
            .extend(interleaved.iter().copied());
    }

    /// Configures a continuous sine wave generator emitted whenever `mic_queue` is empty.
    pub fn set_mic_tone(&self, freq_hz: f32, amplitude: f32) {
        lock_unpoisoned(&self.inner).mic_tone = Some(ToneGenerator {
            freq_hz,
            amplitude,
            phase_rad: 0.0,
        });
    }

    /// Disables the synthetic sine wave generator.
    pub fn clear_mic_tone(&self) {
        lock_unpoisoned(&self.inner).mic_tone = None;
    }

    /// Drains and returns all interleaved speaker samples captured from the output stream.
    pub fn take_speaker_output(&self) -> Vec<f32> {
        std::mem::take(&mut lock_unpoisoned(&self.inner).speaker_captured)
    }

    /// Returns the number of captured speaker samples currently buffered.
    pub fn speaker_output_len(&self) -> usize {
        lock_unpoisoned(&self.inner).speaker_captured.len()
    }

    /// Enables simulated acoustic echo coupling from speaker output into mic input.
    pub fn set_echo_coupling(&self, delay_frames: usize, gain: f32) {
        let mut guard = lock_unpoisoned(&self.inner);
        let mut line = VecDeque::with_capacity(delay_frames + 1024);
        line.resize(delay_frames, 0.0);
        guard.echo = Some(EchoCoupling {
            gain,
            mono_delay_line: line,
        });
    }

    /// Disables simulated acoustic echo coupling.
    pub fn clear_echo_coupling(&self) {
        lock_unpoisoned(&self.inner).echo = None;
    }

    /// Simulates an OS stream disconnect or `DeviceChanged` event on an active stream.
    pub fn trigger_stream_error(&self, direction: AudioDirection, reason: &'static str) -> bool {
        let mut guard = lock_unpoisoned(&self.inner);
        let slot = match direction {
            AudioDirection::Input => guard.active_input.take(),
            AudioDirection::Output => guard.active_output.take(),
        };
        if let Some(notifier) = slot {
            notifier.stop.store(true, Ordering::Release);
            if let Ok(mut err_guard) = notifier.errors.try_lock() {
                *err_guard = Some(reason);
            }
            notifier.notify.store(true, Ordering::Release);
            true
        } else {
            false
        }
    }

    /// Causes the next `count` open attempts for `direction` to fail cleanly.
    pub fn set_fail_next_open(&self, direction: AudioDirection, count: usize) {
        let mut guard = lock_unpoisoned(&self.inner);
        match direction {
            AudioDirection::Input => guard.fail_next_input_opens = count,
            AudioDirection::Output => guard.fail_next_output_opens = count,
        }
    }

    /// Returns how many times `open_input_stream` / `open_output_stream` succeeded for `direction`.
    pub fn open_count(&self, direction: AudioDirection) -> usize {
        let guard = lock_unpoisoned(&self.inner);
        match direction {
            AudioDirection::Input => guard.input_open_count,
            AudioDirection::Output => guard.output_open_count,
        }
    }

    /// Returns the device ID currently associated with the active mock stream, if any.
    pub fn active_stream_device_id(&self, direction: AudioDirection) -> Option<String> {
        let guard = lock_unpoisoned(&self.inner);
        match direction {
            AudioDirection::Input => guard.active_input.as_ref().map(|a| a.device_id.clone()),
            AudioDirection::Output => guard.active_output.as_ref().map(|a| a.device_id.clone()),
        }
    }

    fn open_stream_common(
        &self,
        direction: AudioDirection,
        device_id: Option<&str>,
        desired: &AudioStreamConfig,
        errors: StreamErrorSlot,
        notify: Arc<AtomicBool>,
        spawn: impl FnOnce(Arc<Mutex<MockInner>>, Arc<AtomicBool>, u32, u16, usize) -> JoinHandle<()>,
    ) -> Result<OpenedAudioStream, EmumbleError> {
        desired.validate()?;
        let (dev, negotiated, stop) = lock_unpoisoned(&self.inner)
            .prepare_stream_open(direction, device_id, errors, notify)?;
        let join = spawn(
            Arc::clone(&self.inner),
            Arc::clone(&stop),
            negotiated.sample_rate_hz,
            negotiated.channels,
            negotiated.buffer_frames as usize,
        );
        Ok(OpenedAudioStream::new(
            negotiated,
            dev.id,
            dev.name,
            Box::new(MockActiveStream {
                stop,
                join: Some(join),
            }),
        ))
    }
}

impl AudioHal for MockAudioHal {
    fn enumerate_devices(
        &self,
        direction: AudioDirection,
    ) -> Result<Vec<AudioDeviceInfo>, EmumbleError> {
        let guard = lock_unpoisoned(&self.inner);
        let mut list: Vec<_> = guard
            .devices
            .iter()
            .filter(|d| d.direction == direction)
            .cloned()
            .collect();
        list.sort_by(|a, b| {
            b.is_default
                .cmp(&a.is_default)
                .then_with(|| a.name.cmp(&b.name))
        });
        Ok(list)
    }

    fn default_device_id(&self, direction: AudioDirection) -> Result<Option<String>, EmumbleError> {
        let guard = lock_unpoisoned(&self.inner);
        Ok(guard
            .devices
            .iter()
            .find(|d| d.direction == direction && d.is_default)
            .map(|d| d.id.clone()))
    }

    fn open_input_stream(
        &self,
        device_id: Option<&str>,
        desired: &AudioStreamConfig,
        producer: AudioSpscProducer,
        errors: StreamErrorSlot,
        notify: Arc<AtomicBool>,
    ) -> Result<OpenedAudioStream, EmumbleError> {
        self.open_stream_common(
            AudioDirection::Input,
            device_id,
            desired,
            errors,
            notify,
            |inner, stop, rate, ch, frames| {
                spawn_input_pump(inner, stop, rate, ch, frames, producer)
            },
        )
    }

    fn open_output_stream(
        &self,
        device_id: Option<&str>,
        desired: &AudioStreamConfig,
        consumer: AudioSpscConsumer,
        errors: StreamErrorSlot,
        notify: Arc<AtomicBool>,
    ) -> Result<OpenedAudioStream, EmumbleError> {
        self.open_stream_common(
            AudioDirection::Output,
            device_id,
            desired,
            errors,
            notify,
            |inner, stop, _rate, ch, frames| spawn_output_pump(inner, stop, ch, frames, consumer),
        )
    }
}
