//! [`AudioHal`] trait implementation for [`super::MockAudioHal`].

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;

use emumble_core::error::EmumbleError;

use super::MockAudioHal;
use super::pump::{spawn_input_pump, spawn_output_pump};
use super::state::{ActiveStreamNotifier, MockActiveStream};
use crate::hal::{AudioHal, OpenedAudioStream};
use crate::ring::{AudioSpscConsumer, AudioSpscProducer};
use crate::traits::{AudioDeviceInfo, AudioDirection, AudioError, AudioStreamConfig, SampleFormat};

impl AudioHal for MockAudioHal {
    fn enumerate_devices(
        &self,
        direction: AudioDirection,
    ) -> Result<Vec<AudioDeviceInfo>, EmumbleError> {
        let guard = self.inner.lock().expect("mock lock");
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
        let guard = self.inner.lock().expect("mock lock");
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
        errors: Arc<Mutex<Option<String>>>,
        notify: Arc<AtomicBool>,
    ) -> Result<OpenedAudioStream, EmumbleError> {
        desired.validate()?;
        let mut guard = self.inner.lock().expect("mock lock");
        if guard.fail_next_input_opens > 0 {
            guard.fail_next_input_opens -= 1;
            return Err(
                AudioError::BackendUnavailable("mock input open failure".to_owned()).into(),
            );
        }
        let dev = guard.resolve_device(AudioDirection::Input, device_id)?;
        let rate = dev.sample_rate_hz;
        let channels = dev.channels;
        let frames_10ms = (u64::from(rate) * 10).div_ceil(1000).max(1) as u32;
        let negotiated = AudioStreamConfig {
            device_id: Some(dev.id.clone()),
            sample_rate_hz: rate,
            channels,
            buffer_frames: frames_10ms,
            sample_format: SampleFormat::F32,
        };
        guard.input_open_count += 1;
        let stop = Arc::new(AtomicBool::new(false));
        guard.active_input = Some(ActiveStreamNotifier {
            stop: Arc::clone(&stop),
            errors,
            notify,
            device_id: dev.id.clone(),
        });
        drop(guard);

        let join = spawn_input_pump(
            Arc::clone(&self.inner),
            Arc::clone(&stop),
            rate,
            channels,
            frames_10ms as usize,
            producer,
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

    fn open_output_stream(
        &self,
        device_id: Option<&str>,
        desired: &AudioStreamConfig,
        consumer: AudioSpscConsumer,
        errors: Arc<Mutex<Option<String>>>,
        notify: Arc<AtomicBool>,
    ) -> Result<OpenedAudioStream, EmumbleError> {
        desired.validate()?;
        let mut guard = self.inner.lock().expect("mock lock");
        if guard.fail_next_output_opens > 0 {
            guard.fail_next_output_opens -= 1;
            return Err(
                AudioError::BackendUnavailable("mock output open failure".to_owned()).into(),
            );
        }
        let dev = guard.resolve_device(AudioDirection::Output, device_id)?;
        let rate = dev.sample_rate_hz;
        let channels = dev.channels;
        let frames_10ms = (u64::from(rate) * 10).div_ceil(1000).max(1) as u32;
        let negotiated = AudioStreamConfig {
            device_id: Some(dev.id.clone()),
            sample_rate_hz: rate,
            channels,
            buffer_frames: frames_10ms,
            sample_format: SampleFormat::F32,
        };
        guard.output_open_count += 1;
        let stop = Arc::new(AtomicBool::new(false));
        guard.active_output = Some(ActiveStreamNotifier {
            stop: Arc::clone(&stop),
            errors,
            notify,
            device_id: dev.id.clone(),
        });
        drop(guard);

        let join = spawn_output_pump(
            Arc::clone(&self.inner),
            Arc::clone(&stop),
            rate,
            channels,
            frames_10ms as usize,
            consumer,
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
