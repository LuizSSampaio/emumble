//! Shared internal state for [`super::MockAudioHal`].

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use emumble_core::error::EmumbleError;

use crate::hal::ActiveAudioStream;
use crate::traits::{
    AudioDeviceInfo, AudioDirection, AudioError, INTERNAL_SAMPLE_RATE_HZ, validate_device_id,
};

#[derive(Debug, Clone)]
pub(super) struct EchoCoupling {
    pub gain: f32,
    pub mono_delay_line: VecDeque<f32>,
}

#[derive(Debug, Clone)]
pub(super) struct ToneGenerator {
    pub freq_hz: f32,
    pub amplitude: f32,
    pub phase_rad: f64,
}

#[derive(Debug)]
pub(super) struct ActiveStreamNotifier {
    pub stop: Arc<AtomicBool>,
    pub errors: Arc<Mutex<Option<String>>>,
    pub notify: Arc<AtomicBool>,
    pub device_id: String,
}

#[derive(Debug)]
pub(super) struct MockInner {
    pub devices: Vec<AudioDeviceInfo>,
    pub mic_queue: VecDeque<f32>,
    pub mic_tone: Option<ToneGenerator>,
    pub speaker_captured: Vec<f32>,
    pub echo: Option<EchoCoupling>,
    pub active_input: Option<ActiveStreamNotifier>,
    pub active_output: Option<ActiveStreamNotifier>,
    pub fail_next_input_opens: usize,
    pub fail_next_output_opens: usize,
    pub input_open_count: usize,
    pub output_open_count: usize,
}

impl MockInner {
    pub(super) fn with_default_devices() -> Self {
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

    pub(super) fn resolve_device(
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
}

pub(super) struct MockActiveStream {
    pub stop: Arc<AtomicBool>,
    pub join: Option<JoinHandle<()>>,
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
