//! CPAL stream format negotiation and opening for capture and playback.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use cpal::traits::{DeviceTrait, StreamTrait};
use emumble_core::error::EmumbleError;

use super::callbacks::{build_typed_input_stream, build_typed_output_stream};
use super::devices::{device_display_name, device_id_string};
use crate::hal::{ActiveAudioStream, OpenedAudioStream};
use crate::ring::{AudioSpscConsumer, AudioSpscProducer};
use crate::traits::{AudioError, AudioStreamConfig, SampleFormat};

struct CpalActiveStream {
    _stream: cpal::Stream,
}

impl ActiveAudioStream for CpalActiveStream {}

struct NegotiatedCpalConfig {
    cpal_config: cpal::StreamConfig,
    format: SampleFormat,
    app_config: AudioStreamConfig,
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

pub(super) fn open_input(
    device: &cpal::Device,
    desired: &AudioStreamConfig,
    producer: AudioSpscProducer,
    errors: Arc<Mutex<Option<String>>>,
    notify: Arc<AtomicBool>,
) -> Result<OpenedAudioStream, EmumbleError> {
    let dev_id = device_id_string(device)
        .ok_or_else(|| AudioError::DeviceNotFound("input device has no id".to_owned()))?;
    let dev_name = device_display_name(device, &dev_id);

    let default_cfg = device.default_input_config().ok();
    let ranges = device
        .supported_input_configs()
        .map(|iter| iter.collect::<Vec<_>>())
        .unwrap_or_default();

    let negotiated = negotiate_from_ranges(
        ranges.into_iter(),
        default_cfg,
        desired,
        Some(dev_id.clone()),
    )
    .ok_or_else(|| {
        AudioError::BackendUnavailable(format!(
            "no supported F32/I16/I32 input format for {dev_name}"
        ))
    })?;

    let stream = build_typed_input_stream(
        device,
        negotiated.cpal_config,
        negotiated.format,
        producer,
        errors,
        notify,
    )
    .map_err(|err| AudioError::BackendUnavailable(format!("failed to open input stream: {err}")))?;

    stream.play().map_err(|err| {
        AudioError::BackendUnavailable(format!("failed to start input stream: {err}"))
    })?;

    Ok(OpenedAudioStream::new(
        negotiated.app_config,
        dev_id,
        dev_name,
        Box::new(CpalActiveStream { _stream: stream }),
    ))
}

pub(super) fn open_output(
    device: &cpal::Device,
    desired: &AudioStreamConfig,
    consumer: AudioSpscConsumer,
    errors: Arc<Mutex<Option<String>>>,
    notify: Arc<AtomicBool>,
) -> Result<OpenedAudioStream, EmumbleError> {
    let dev_id = device_id_string(device)
        .ok_or_else(|| AudioError::DeviceNotFound("output device has no id".to_owned()))?;
    let dev_name = device_display_name(device, &dev_id);

    let default_cfg = device.default_output_config().ok();
    let ranges = device
        .supported_output_configs()
        .map(|iter| iter.collect::<Vec<_>>())
        .unwrap_or_default();

    let negotiated = negotiate_from_ranges(
        ranges.into_iter(),
        default_cfg,
        desired,
        Some(dev_id.clone()),
    )
    .ok_or_else(|| {
        AudioError::BackendUnavailable(format!(
            "no supported F32/I16/I32 output format for {dev_name}"
        ))
    })?;

    let stream = build_typed_output_stream(
        device,
        negotiated.cpal_config,
        negotiated.format,
        consumer,
        errors,
        notify,
    )
    .map_err(|err| {
        AudioError::BackendUnavailable(format!("failed to open output stream: {err}"))
    })?;

    stream.play().map_err(|err| {
        AudioError::BackendUnavailable(format!("failed to start output stream: {err}"))
    })?;

    Ok(OpenedAudioStream::new(
        negotiated.app_config,
        dev_id,
        dev_name,
        Box::new(CpalActiveStream { _stream: stream }),
    ))
}
