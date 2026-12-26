//! Headless mock Audio HAL for deterministic CI testing without physical audio hardware.

mod hal_impl;
mod pump;
mod state;

use std::collections::VecDeque;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use self::state::{EchoCoupling, MockInner, ToneGenerator};
use crate::traits::{AudioDeviceInfo, AudioDirection, AudioError};

/// Deterministic in-memory [`crate::hal::AudioHal`] for headless unit, integration, and E2E tests.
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
        let mut guard = self.inner.lock().expect("mock lock");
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
        let mut guard = self.inner.lock().expect("mock lock");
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
        let mut guard = self.inner.lock().expect("mock lock");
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
        let mut guard = self.inner.lock().expect("mock lock");
        guard.mic_queue.extend(interleaved.iter().copied());
    }

    /// Configures a continuous sine wave generator emitted whenever `mic_queue` is empty.
    pub fn set_mic_tone(&self, freq_hz: f32, amplitude: f32) {
        let mut guard = self.inner.lock().expect("mock lock");
        guard.mic_tone = Some(ToneGenerator {
            freq_hz,
            amplitude,
            phase_rad: 0.0,
        });
    }

    /// Disables the synthetic sine wave generator.
    pub fn clear_mic_tone(&self) {
        self.inner.lock().expect("mock lock").mic_tone = None;
    }

    /// Drains and returns all interleaved speaker samples captured from the output stream.
    pub fn take_speaker_output(&self) -> Vec<f32> {
        let mut guard = self.inner.lock().expect("mock lock");
        std::mem::take(&mut guard.speaker_captured)
    }

    /// Returns the number of captured speaker samples currently buffered.
    pub fn speaker_output_len(&self) -> usize {
        self.inner.lock().expect("mock lock").speaker_captured.len()
    }

    /// Enables simulated acoustic echo coupling from speaker output into mic input.
    pub fn set_echo_coupling(&self, delay_frames: usize, gain: f32) {
        let mut guard = self.inner.lock().expect("mock lock");
        let mut line = VecDeque::with_capacity(delay_frames + 1024);
        line.resize(delay_frames, 0.0);
        guard.echo = Some(EchoCoupling {
            gain,
            mono_delay_line: line,
        });
    }

    /// Disables simulated acoustic echo coupling.
    pub fn clear_echo_coupling(&self) {
        self.inner.lock().expect("mock lock").echo = None;
    }

    /// Simulates an OS stream disconnect or `DeviceChanged` event on an active stream.
    pub fn trigger_stream_error(&self, direction: AudioDirection, reason: &str) -> bool {
        let mut guard = self.inner.lock().expect("mock lock");
        let slot = match direction {
            AudioDirection::Input => guard.active_input.take(),
            AudioDirection::Output => guard.active_output.take(),
        };
        if let Some(notifier) = slot {
            notifier.stop.store(true, Ordering::Release);
            if let Ok(mut err_guard) = notifier.errors.try_lock() {
                *err_guard = Some(reason.to_owned());
            }
            notifier.notify.store(true, Ordering::Release);
            true
        } else {
            false
        }
    }

    /// Causes the next `count` open attempts for `direction` to fail cleanly.
    pub fn set_fail_next_open(&self, direction: AudioDirection, count: usize) {
        let mut guard = self.inner.lock().expect("mock lock");
        match direction {
            AudioDirection::Input => guard.fail_next_input_opens = count,
            AudioDirection::Output => guard.fail_next_output_opens = count,
        }
    }

    /// Returns how many times `open_input_stream` / `open_output_stream` succeeded for `direction`.
    pub fn open_count(&self, direction: AudioDirection) -> usize {
        let guard = self.inner.lock().expect("mock lock");
        match direction {
            AudioDirection::Input => guard.input_open_count,
            AudioDirection::Output => guard.output_open_count,
        }
    }

    /// Returns the device ID currently associated with the active mock stream, if any.
    pub fn active_stream_device_id(&self, direction: AudioDirection) -> Option<String> {
        let guard = self.inner.lock().expect("mock lock");
        match direction {
            AudioDirection::Input => guard.active_input.as_ref().map(|a| a.device_id.clone()),
            AudioDirection::Output => guard.active_output.as_ref().map(|a| a.device_id.clone()),
        }
    }
}
