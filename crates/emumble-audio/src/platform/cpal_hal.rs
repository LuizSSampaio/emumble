//! CPAL 0.18.2 hardware audio HAL for Linux (PipeWire/PulseAudio/ALSA) and Windows (WASAPI).
//!
//! Always constructs a fresh `cpal::default_host()` per enumeration or stream open so
//! PipeWire's internal host device vector never serves stale snapshots after hot-plug events.

mod callbacks;

use std::str::FromStr;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use emumble_core::error::EmumbleError;

use self::callbacks::{build_typed_input_stream, build_typed_output_stream};
use crate::hal::{ActiveAudioStream, AudioHal, OpenedAudioStream, StreamErrorSlot};
use crate::platform::{AudioBackendKind, AudioPlatformInfo, current_platform_audio_info};
use crate::ring::{AudioSpscConsumer, AudioSpscProducer};
use crate::traits::{
    AudioDeviceInfo, AudioDirection, AudioError, AudioStreamConfig, INTERNAL_SAMPLE_RATE_HZ,
    SampleFormat, validate_device_id,
};

struct CpalActiveStream {
    _stream: cpal::Stream,
}

impl ActiveAudioStream for CpalActiveStream {}

struct NegotiatedCpalConfig {
    cpal_config: cpal::StreamConfig,
    format: SampleFormat,
    app_config: AudioStreamConfig,
}

/// Concrete [`AudioHal`] backed by `cpal 0.18.2` on Linux and Windows.
#[derive(Debug, Default, Clone)]
pub struct CpalAudioHal {
    preferred_host: Option<cpal::HostId>,
}

impl CpalAudioHal {
    /// Creates a new `CpalAudioHal` using `cpal::default_host()` on each operation.
    pub fn new() -> Self {
        Self {
            preferred_host: None,
        }
    }

    /// Creates a `CpalAudioHal` pinned to a specific `cpal::HostId`.
    pub fn with_host_id(host_id: cpal::HostId) -> Self {
        Self {
            preferred_host: Some(host_id),
        }
    }

    fn fresh_host(&self) -> Result<cpal::Host, EmumbleError> {
        match self.preferred_host {
            Some(id) => cpal::host_from_id(id).map_err(|err| {
                AudioError::BackendUnavailable(format!("cpal host {id:?} unavailable: {err}"))
                    .into()
            }),
            None => Ok(cpal::default_host()),
        }
    }

    fn host_platform_info(&self) -> AudioPlatformInfo {
        let mut base = current_platform_audio_info();
        if let Ok(host) = self.fresh_host() {
            base.primary_backend = match host.id() {
                #[cfg(target_os = "linux")]
                cpal::HostId::PipeWire => AudioBackendKind::PipeWire,
                #[cfg(target_os = "linux")]
                cpal::HostId::PulseAudio => AudioBackendKind::PulseAudio,
                #[cfg(target_os = "linux")]
                cpal::HostId::Alsa => AudioBackendKind::Alsa,
                #[cfg(target_os = "windows")]
                cpal::HostId::Wasapi => AudioBackendKind::Wasapi,
                #[allow(unreachable_patterns)]
                _ => base.primary_backend,
            };
        }
        base
    }

    fn open_stream(
        &self,
        direction: AudioDirection,
        device_id: Option<&str>,
        desired: &AudioStreamConfig,
        build: impl FnOnce(
            &cpal::Device,
            cpal::StreamConfig,
            SampleFormat,
        ) -> Result<cpal::Stream, cpal::Error>,
    ) -> Result<OpenedAudioStream, EmumbleError> {
        desired.validate()?;
        let host = self.fresh_host()?;
        let device = find_device(&host, direction, device_id)?;
        let label = match direction {
            AudioDirection::Input => "input",
            AudioDirection::Output => "output",
        };
        let dev_id = device_id_string(&device)
            .ok_or_else(|| AudioError::DeviceNotFound(format!("{label} device has no id")))?;
        let dev_name = device_display_name(&device, &dev_id);

        let (default_cfg, ranges) = match direction {
            AudioDirection::Input => (
                device.default_input_config().ok(),
                device
                    .supported_input_configs()
                    .map(Iterator::collect::<Vec<_>>)
                    .unwrap_or_default(),
            ),
            AudioDirection::Output => (
                device.default_output_config().ok(),
                device
                    .supported_output_configs()
                    .map(Iterator::collect::<Vec<_>>)
                    .unwrap_or_default(),
            ),
        };

        let negotiated = negotiate_from_ranges(
            ranges.into_iter(),
            default_cfg,
            desired,
            Some(dev_id.clone()),
        )
        .ok_or_else(|| {
            AudioError::BackendUnavailable(format!(
                "no supported F32/I16/I32 {label} format for {dev_name}"
            ))
        })?;

        let stream = build(&device, negotiated.cpal_config, negotiated.format).map_err(|err| {
            AudioError::BackendUnavailable(format!("failed to open {label} stream: {err}"))
        })?;
        stream.play().map_err(|err| {
            AudioError::BackendUnavailable(format!("failed to start {label} stream: {err}"))
        })?;

        Ok(OpenedAudioStream::new(
            negotiated.app_config,
            dev_id,
            dev_name,
            Box::new(CpalActiveStream { _stream: stream }),
        ))
    }
}

impl AudioHal for CpalAudioHal {
    fn enumerate_devices(
        &self,
        direction: AudioDirection,
    ) -> Result<Vec<AudioDeviceInfo>, EmumbleError> {
        let host = self.fresh_host()?;
        enumerate_devices(&host, direction)
    }

    fn default_device_id(&self, direction: AudioDirection) -> Result<Option<String>, EmumbleError> {
        let host = self.fresh_host()?;
        Ok(default_device_id(&host, direction))
    }

    fn open_input_stream(
        &self,
        device_id: Option<&str>,
        desired: &AudioStreamConfig,
        producer: AudioSpscProducer,
        errors: StreamErrorSlot,
        notify: Arc<AtomicBool>,
    ) -> Result<OpenedAudioStream, EmumbleError> {
        self.open_stream(
            AudioDirection::Input,
            device_id,
            desired,
            |device, cfg, fmt| build_typed_input_stream(device, cfg, fmt, producer, errors, notify),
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
        self.open_stream(
            AudioDirection::Output,
            device_id,
            desired,
            |device, cfg, fmt| {
                build_typed_output_stream(device, cfg, fmt, consumer, errors, notify)
            },
        )
    }

    fn platform_info(&self) -> AudioPlatformInfo {
        self.host_platform_info()
    }
}

fn device_id_string(device: &cpal::Device) -> Option<String> {
    device.id().ok().map(|id| id.to_string())
}

fn device_display_name(device: &cpal::Device, fallback: &str) -> String {
    device
        .description()
        .map(|desc| desc.name().to_owned())
        .unwrap_or_else(|_| fallback.to_owned())
}

fn default_device_id(host: &cpal::Host, direction: AudioDirection) -> Option<String> {
    let device = match direction {
        AudioDirection::Input => host.default_input_device(),
        AudioDirection::Output => host.default_output_device(),
    }?;
    device_id_string(&device)
}

fn enumerate_devices(
    host: &cpal::Host,
    direction: AudioDirection,
) -> Result<Vec<AudioDeviceInfo>, EmumbleError> {
    let default_id = default_device_id(host, direction);
    let mut out = Vec::new();

    let iter_res = match direction {
        AudioDirection::Input => host.input_devices(),
        AudioDirection::Output => host.output_devices(),
    };
    let devices = iter_res.map_err(|err| {
        AudioError::BackendUnavailable(format!("failed to enumerate audio devices: {err}"))
    })?;

    for device in devices {
        let Some(id) = device_id_string(&device) else {
            continue;
        };
        let name = device_display_name(&device, &id);
        let (sample_rate_hz, channels) = match direction {
            AudioDirection::Input => device
                .default_input_config()
                .map(|cfg| (cfg.sample_rate(), cfg.channels()))
                .unwrap_or((INTERNAL_SAMPLE_RATE_HZ, 1)),
            AudioDirection::Output => device
                .default_output_config()
                .map(|cfg| (cfg.sample_rate(), cfg.channels()))
                .unwrap_or((INTERNAL_SAMPLE_RATE_HZ, 2)),
        };
        let is_default = default_id.as_deref() == Some(id.as_str());
        out.push(AudioDeviceInfo {
            id,
            name,
            direction,
            is_default,
            sample_rate_hz,
            channels,
        });
    }

    out.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.id.cmp(&b.id))
    });
    Ok(out)
}

fn find_device(
    host: &cpal::Host,
    direction: AudioDirection,
    device_id: Option<&str>,
) -> Result<cpal::Device, EmumbleError> {
    let Some(requested_id) = device_id else {
        let default = match direction {
            AudioDirection::Input => host.default_input_device(),
            AudioDirection::Output => host.default_output_device(),
        };
        return default.ok_or_else(|| {
            AudioError::DeviceNotFound(format!("no default {direction:?} audio device available"))
                .into()
        });
    };

    validate_device_id(requested_id)?;

    if let Ok(parsed) = cpal::DeviceId::from_str(requested_id)
        && let Some(dev) = host.device_by_id(&parsed)
    {
        let supports_dir = match direction {
            AudioDirection::Input => dev.supports_input(),
            AudioDirection::Output => dev.supports_output(),
        };
        if supports_dir {
            return Ok(dev);
        }
    }

    let iter_res = match direction {
        AudioDirection::Input => host.input_devices(),
        AudioDirection::Output => host.output_devices(),
    };
    let devices = iter_res.map_err(|err| {
        AudioError::BackendUnavailable(format!("failed to scan audio devices: {err}"))
    })?;

    for dev in devices {
        if device_id_string(&dev).as_deref() == Some(requested_id) {
            return Ok(dev);
        }
    }

    Err(AudioError::DeviceNotFound(format!(
        "{direction:?} audio device '{requested_id}' not found"
    ))
    .into())
}

fn map_cpal_format(fmt: cpal::SampleFormat) -> Option<SampleFormat> {
    match fmt {
        cpal::SampleFormat::F32 => Some(SampleFormat::F32),
        cpal::SampleFormat::I16 => Some(SampleFormat::I16),
        cpal::SampleFormat::I32 => Some(SampleFormat::I32),
        _ => None,
    }
}

fn format_rank(fmt: SampleFormat, preferred: SampleFormat) -> u8 {
    if fmt == preferred {
        return 10;
    }
    match fmt {
        SampleFormat::F32 => 3,
        SampleFormat::I16 => 2,
        SampleFormat::I32 => 1,
    }
}

fn compute_buffer_frames(
    rate_hz: u32,
    desired: &AudioStreamConfig,
    supported: &cpal::SupportedBufferSize,
) -> u32 {
    let target_10ms = if rate_hz == desired.sample_rate_hz {
        desired.buffer_frames.max(1)
    } else {
        (u64::from(rate_hz) * 10).div_ceil(1000).max(1) as u32
    };
    match *supported {
        cpal::SupportedBufferSize::Range { min, max } => target_10ms.clamp(min.max(1), max.max(1)),
        cpal::SupportedBufferSize::Unknown => target_10ms,
    }
}

fn negotiate_from_ranges<I>(
    ranges: I,
    default_cfg: Option<cpal::SupportedStreamConfig>,
    desired: &AudioStreamConfig,
    device_id: Option<String>,
) -> Option<NegotiatedCpalConfig>
where
    I: Iterator<Item = cpal::SupportedStreamConfigRange>,
{
    let mut best_score: Option<(u8, u8, u8, u8)> = None;
    let mut best_choice: Option<(u32, u16, SampleFormat, cpal::SupportedBufferSize)> = None;

    for range in ranges {
        let Some(fmt) = map_cpal_format(range.sample_format()) else {
            continue;
        };
        let exact_ch = u8::from(range.channels() == desired.channels);
        let rate = if range.contains_rate(desired.sample_rate_hz) {
            desired.sample_rate_hz
        } else if range.contains_rate(48_000) {
            48_000
        } else if let Some(ref def) = default_cfg
            && range.contains_rate(def.sample_rate())
        {
            def.sample_rate()
        } else {
            range.max_sample_rate()
        };
        let exact_rate = u8::from(rate == desired.sample_rate_hz);
        let matches_def_ch = u8::from(
            default_cfg
                .as_ref()
                .is_some_and(|d| d.channels() == range.channels()),
        );
        let fmt_score = format_rank(fmt, desired.sample_format);
        let score = (exact_ch, exact_rate, fmt_score, matches_def_ch);
        if best_score.is_none_or(|prev| score > prev) {
            best_score = Some(score);
            best_choice = Some((rate, range.channels(), fmt, *range.buffer_size()));
        }
    }

    let (rate, channels, fmt, buf_range) = best_choice.or_else(|| {
        default_cfg.and_then(|def| {
            map_cpal_format(def.sample_format())
                .map(|fmt| (def.sample_rate(), def.channels(), fmt, *def.buffer_size()))
        })
    })?;

    let frames = compute_buffer_frames(rate, desired, &buf_range);
    Some(NegotiatedCpalConfig {
        cpal_config: cpal::StreamConfig {
            channels,
            sample_rate: rate,
            buffer_size: cpal::BufferSize::Fixed(frames),
        },
        format: fmt,
        app_config: AudioStreamConfig {
            device_id,
            sample_rate_hz: rate,
            channels,
            buffer_frames: frames,
            sample_format: fmt,
        },
    })
}
