//! WASAPI `AudioClient` loopback stream opening, packet draining, and PCM decoding.

use std::collections::VecDeque;

use tokio::sync::mpsc;
use wasapi::{
    AudioCaptureClient, AudioClient, DeviceEnumerator, Direction, Handle, SampleType, StreamMode,
    WasapiError, WaveFormat,
};
use windows::Win32::Media::Audio::AUDCLNT_E_DEVICE_INVALIDATED;

use crate::hal::RawLoopbackChunk;
use crate::traits::MediaError;

pub(super) struct ActiveStream {
    pub(super) device_id: String,
    pub(super) mix_fmt: WaveFormat,
    pub(super) audio_client: AudioClient,
    pub(super) capture_client: AudioCaptureClient,
    pub(super) h_event: Handle,
}

impl ActiveStream {
    pub(super) fn open(
        enumerator: &DeviceEnumerator,
        target_id: Option<&str>,
    ) -> Result<Self, MediaError> {
        let device = match target_id {
            Some(id) => enumerator.get_device(id).map_err(|err| {
                MediaError::SourceNotFound(format!("wasapi render device '{id}' not found: {err}"))
            })?,
            None => enumerator
                .get_default_device(Direction::Render)
                .map_err(|err| {
                    MediaError::BackendUnavailable(format!(
                        "no default wasapi render device: {err}"
                    ))
                })?,
        };
        let device_id = device.get_id().unwrap_or_else(|_| {
            target_id
                .map(str::to_owned)
                .unwrap_or_else(|| "wasapi-default".to_owned())
        });
        let mut audio_client = device.get_iaudioclient().map_err(|err| {
            MediaError::BackendUnavailable(format!("wasapi get_iaudioclient failed: {err}"))
        })?;
        let mix_fmt = audio_client.get_mixformat().map_err(|err| {
            MediaError::BackendUnavailable(format!("wasapi get_mixformat failed: {err}"))
        })?;
        let (def_period, _) = audio_client
            .get_device_period()
            .unwrap_or((100_000, 100_000));
        let mode = StreamMode::EventsShared {
            autoconvert: false,
            buffer_duration_hns: def_period.max(100_000),
        };
        audio_client
            .initialize_client(&mix_fmt, Direction::Capture, mode, None)
            .map_err(|err| {
                MediaError::BackendUnavailable(format!("wasapi loopback initialize failed: {err}"))
            })?;
        let h_event = audio_client.set_get_eventhandle().map_err(|err| {
            MediaError::BackendUnavailable(format!("wasapi set_get_eventhandle failed: {err}"))
        })?;
        let capture_client = audio_client.get_audiocaptureclient().map_err(|err| {
            MediaError::BackendUnavailable(format!("wasapi get_audiocaptureclient failed: {err}"))
        })?;
        audio_client.start_stream().map_err(|err| {
            MediaError::BackendUnavailable(format!("wasapi start_stream failed: {err}"))
        })?;

        Ok(Self {
            device_id,
            mix_fmt,
            audio_client,
            capture_client,
            h_event,
        })
    }
}

pub(super) fn drain_packets(
    stream: &ActiveStream,
    byte_deque: &mut VecDeque<u8>,
    raw_tx: &mpsc::Sender<RawLoopbackChunk>,
    rate_hz: u32,
    channels: u16,
) -> Result<usize, WasapiError> {
    let mut packets_read = 0usize;
    while let Some(next_frames) = stream.capture_client.get_next_packet_size()? {
        if next_frames == 0 {
            break;
        }
        byte_deque.clear();
        let info = stream
            .capture_client
            .read_from_device_to_deque(byte_deque)?;
        packets_read += 1;
        let samples = if info.flags.silent {
            vec![0.0; (next_frames as usize) * usize::from(channels)]
        } else {
            decode_bytes_to_f32(byte_deque.make_contiguous(), &stream.mix_fmt)
        };
        if !samples.is_empty() {
            let _ = raw_tx.try_send(RawLoopbackChunk {
                samples_interleaved: samples,
                sample_rate_hz: rate_hz,
                channels,
                is_silent: info.flags.silent,
            });
        }
    }
    Ok(packets_read)
}

pub(super) fn emit_silence_chunk(
    raw_tx: &mpsc::Sender<RawLoopbackChunk>,
    rate_hz: u32,
    channels: u16,
    duration_ms: u32,
) {
    let frames = ((u64::from(rate_hz) * u64::from(duration_ms)) / 1000).max(1) as usize;
    let _ = raw_tx.try_send(RawLoopbackChunk {
        samples_interleaved: vec![0.0; frames * usize::from(channels)],
        sample_rate_hz: rate_hz,
        channels,
        is_silent: true,
    });
}

pub(super) fn is_device_invalidated(err: &WasapiError) -> bool {
    matches!(
        err,
        WasapiError::Windows(win_err) if win_err.code() == AUDCLNT_E_DEVICE_INVALIDATED
    )
}

fn decode_bytes_to_f32(bytes: &[u8], fmt: &WaveFormat) -> Vec<f32> {
    let bits = fmt.get_bitspersample();
    match (fmt.get_subformat(), bits) {
        (Ok(SampleType::Float), 32) => bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect(),
        (Ok(SampleType::Float), 64) => bytes
            .as_chunks::<8>()
            .0
            .iter()
            .map(|b| f64::from_le_bytes(*b) as f32)
            .collect(),
        (Ok(SampleType::Int), 16) => bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| f32::from(i16::from_le_bytes(*b)) / 32_768.0)
            .collect(),
        (Ok(SampleType::Int), 24) => bytes
            .as_chunks::<3>()
            .0
            .iter()
            .map(|b| {
                let sign = if b[2] & 0x80 != 0 { 0xff } else { 0 };
                let raw = i32::from_le_bytes([b[0], b[1], b[2], sign]);
                (raw as f32) / 8_388_608.0
            })
            .collect(),
        (Ok(SampleType::Int), 32) => bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| (i32::from_le_bytes(*b) as f64 / 2_147_483_648.0) as f32)
            .collect(),
        _ => Vec::new(),
    }
}
