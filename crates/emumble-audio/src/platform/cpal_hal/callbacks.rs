//! Real-time CPAL stream data & error callbacks (zero allocation, zero blocking locks, zero logging).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use cpal::traits::DeviceTrait;

use crate::ring::{AudioSpscConsumer, AudioSpscProducer};
use crate::traits::SampleFormat;

// Divisible by 1, 2, 3, 4, 5, 6, 8, 10, 12 for whole multi-channel frame transfers.
const STACK_CHUNK_LEN: usize = 240;

fn classify_cpal_error(kind: cpal::ErrorKind) -> Option<&'static str> {
    match kind {
        // Non-fatal transient warnings must not tear down an active stream.
        cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied => None,
        cpal::ErrorKind::DeviceChanged => Some("audio default device changed"),
        cpal::ErrorKind::DeviceNotAvailable => Some("audio device disconnected"),
        cpal::ErrorKind::StreamInvalidated => Some("audio stream invalidated"),
        cpal::ErrorKind::HostUnavailable => Some("audio host unavailable"),
        cpal::ErrorKind::DeviceBusy => Some("audio device busy"),
        cpal::ErrorKind::PermissionDenied => Some("audio permission denied"),
        cpal::ErrorKind::UnsupportedConfig => Some("unsupported audio config"),
        cpal::ErrorKind::UnsupportedOperation => Some("unsupported audio operation"),
        cpal::ErrorKind::InvalidInput => Some("invalid audio input"),
        cpal::ErrorKind::ResourceExhausted => Some("audio resource exhausted"),
        cpal::ErrorKind::BackendError => Some("audio backend error"),
        cpal::ErrorKind::Other | _ => Some("audio stream error"),
    }
}

pub(super) fn make_error_callback(
    errors: Arc<Mutex<Option<String>>>,
    notify: Arc<AtomicBool>,
) -> impl FnMut(cpal::Error) + Send + 'static {
    move |err: cpal::Error| {
        let Some(label) = classify_cpal_error(err.kind()) else {
            return;
        };
        if let Ok(mut guard) = errors.try_lock() {
            *guard = Some(label.to_owned());
        }
        notify.store(true, Ordering::Release);
    }
}

#[inline]
fn aligned_chunk_len(channels: u16) -> usize {
    let ch = usize::from(channels.max(1));
    (STACK_CHUNK_LEN / ch).max(1) * ch
}

#[inline]
fn aligned_sample_len(total_samples: usize, channels: u16) -> usize {
    let ch = usize::from(channels.max(1));
    (total_samples / ch) * ch
}

pub(super) fn build_typed_input_stream(
    device: &cpal::Device,
    cfg: cpal::StreamConfig,
    format: SampleFormat,
    mut producer: AudioSpscProducer,
    errors: Arc<Mutex<Option<String>>>,
    notify: Arc<AtomicBool>,
) -> Result<cpal::Stream, cpal::Error> {
    let err_cb = make_error_callback(errors, notify);
    let channels = cfg.channels;
    let chunk_len = aligned_chunk_len(channels);
    match format {
        SampleFormat::F32 => device.build_input_stream(
            cfg,
            move |data: &[f32], _| {
                let usable = aligned_sample_len(data.len(), channels);
                let _ = producer.push_samples_zero_alloc(&data[..usable]);
            },
            err_cb,
            None,
        ),
        SampleFormat::I16 => device.build_input_stream(
            cfg,
            move |data: &[i16], _| {
                let mut buf = [0.0_f32; STACK_CHUNK_LEN];
                let usable = aligned_sample_len(data.len(), channels);
                for chunk in data[..usable].chunks(chunk_len) {
                    for (dst, &src) in buf.iter_mut().zip(chunk.iter()) {
                        *dst = f32::from(src) * (1.0 / 32_768.0);
                    }
                    let _ = producer.push_samples_zero_alloc(&buf[..chunk.len()]);
                }
            },
            err_cb,
            None,
        ),
        SampleFormat::I32 => device.build_input_stream(
            cfg,
            move |data: &[i32], _| {
                let mut buf = [0.0_f32; STACK_CHUNK_LEN];
                let usable = aligned_sample_len(data.len(), channels);
                for chunk in data[..usable].chunks(chunk_len) {
                    for (dst, &src) in buf.iter_mut().zip(chunk.iter()) {
                        *dst = (f64::from(src) / 2_147_483_648.0) as f32;
                    }
                    let _ = producer.push_samples_zero_alloc(&buf[..chunk.len()]);
                }
            },
            err_cb,
            None,
        ),
    }
}

pub(super) fn build_typed_output_stream(
    device: &cpal::Device,
    cfg: cpal::StreamConfig,
    format: SampleFormat,
    mut consumer: AudioSpscConsumer,
    errors: Arc<Mutex<Option<String>>>,
    notify: Arc<AtomicBool>,
) -> Result<cpal::Stream, cpal::Error> {
    let err_cb = make_error_callback(errors, notify);
    let channels = cfg.channels;
    let chunk_len = aligned_chunk_len(channels);
    match format {
        SampleFormat::F32 => device.build_output_stream(
            cfg,
            move |data: &mut [f32], _| {
                let usable = aligned_sample_len(data.len(), channels);
                let _ = consumer.pop_or_zero(&mut data[..usable]);
                data[usable..].fill(0.0);
            },
            err_cb,
            None,
        ),
        SampleFormat::I16 => device.build_output_stream(
            cfg,
            move |data: &mut [i16], _| {
                let mut buf = [0.0_f32; STACK_CHUNK_LEN];
                let usable = aligned_sample_len(data.len(), channels);
                for chunk in data[..usable].chunks_mut(chunk_len) {
                    let _ = consumer.pop_or_zero(&mut buf[..chunk.len()]);
                    for (dst, &src) in chunk.iter_mut().zip(buf.iter()) {
                        let clamped = if src.is_finite() {
                            src.clamp(-1.0, 1.0)
                        } else {
                            0.0
                        };
                        *dst = (clamped * 32_767.0).round() as i16;
                    }
                }
                data[usable..].fill(0);
            },
            err_cb,
            None,
        ),
        SampleFormat::I32 => device.build_output_stream(
            cfg,
            move |data: &mut [i32], _| {
                let mut buf = [0.0_f32; STACK_CHUNK_LEN];
                let usable = aligned_sample_len(data.len(), channels);
                for chunk in data[..usable].chunks_mut(chunk_len) {
                    let _ = consumer.pop_or_zero(&mut buf[..chunk.len()]);
                    for (dst, &src) in chunk.iter_mut().zip(buf.iter()) {
                        let clamped = if src.is_finite() {
                            f64::from(src.clamp(-1.0, 1.0))
                        } else {
                            0.0
                        };
                        *dst = (clamped * 2_147_483_647.0).round() as i32;
                    }
                }
                data[usable..].fill(0);
            },
            err_cb,
            None,
        ),
    }
}
