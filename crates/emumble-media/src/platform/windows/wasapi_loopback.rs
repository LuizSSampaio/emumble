//! Windows WASAPI render-endpoint loopback capture HAL (`wasapi`).

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use emumble_core::error::EmumbleError;
use emumble_core::lock_unpoisoned;
use tokio::sync::mpsc;
use tracing::{debug, warn};
use wasapi::{
    AudioCaptureClient, AudioClient, DeviceEnumerator, DeviceEventCallbacks,
    DeviceEventRegistration, Direction, Handle, Role, SampleType, StreamMode, WasapiError,
    WaveFormat,
};
use windows::Win32::Media::Audio::AUDCLNT_E_DEVICE_INVALIDATED;

use super::WasapiLoopbackConfig;
use super::d3d11::ComMtaGuard;
use crate::hal::{ActiveLoopbackSession, LoopbackHal, LoopbackSessionEvent, RawLoopbackChunk};
use crate::platform::LoopbackBackendKind;
use crate::platform::session::{ThreadedLoopbackSession, decode_f32le_bytes, spawn_with_ready};
use crate::traits::{
    LOOPBACK_CHANNELS, LOOPBACK_SAMPLE_RATE_HZ, LoopbackAudioConfig, LoopbackSourceInfo, MediaError,
};

/// WASAPI loopback [`LoopbackHal`] implementation.
#[derive(Debug, Clone, Default)]
pub struct WasapiLoopbackHal {
    config: WasapiLoopbackConfig,
}

impl WasapiLoopbackHal {
    /// Creates a new WASAPI loopback HAL.
    pub fn new(config: WasapiLoopbackConfig) -> Self {
        Self { config }
    }

    /// Returns the WASAPI loopback configuration.
    pub fn config(&self) -> &WasapiLoopbackConfig {
        &self.config
    }
}

impl LoopbackHal for WasapiLoopbackHal {
    fn backend_kind(&self) -> LoopbackBackendKind {
        LoopbackBackendKind::WasapiLoopback
    }

    fn enumerate_sources(&self) -> Result<Vec<LoopbackSourceInfo>, EmumbleError> {
        self.config.validate()?;
        enumerate_wasapi_render_sources()
    }

    fn start_session(
        &self,
        config: &LoopbackAudioConfig,
        raw_tx: mpsc::Sender<RawLoopbackChunk>,
        event_tx: mpsc::Sender<LoopbackSessionEvent>,
    ) -> Result<Box<dyn ActiveLoopbackSession>, EmumbleError> {
        self.config.validate()?;
        config.validate()?;
        let wasapi_cfg = self.config;
        let stop_flag = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop_flag);
        let target_device_id = config.device_id.clone();

        let ((device_id, sample_rate_hz, channels), join) = spawn_with_ready(
            "emumble-wasapi-loopback",
            "wasapi loopback",
            move |ready_tx| {
                run_wasapi_loop(
                    wasapi_cfg,
                    target_device_id,
                    worker_stop,
                    ready_tx,
                    raw_tx,
                    event_tx,
                );
            },
        )?;

        Ok(Box::new(ThreadedLoopbackSession::new(
            device_id,
            sample_rate_hz,
            channels,
            stop_flag,
            join,
        )))
    }
}

#[derive(Clone, Default)]
struct DefaultDeviceSignal {
    changed: Arc<AtomicBool>,
    latest_id: Arc<Mutex<Option<String>>>,
}

impl DefaultDeviceSignal {
    fn take_changed(&self) -> Option<Option<String>> {
        if self.changed.swap(false, Ordering::AcqRel) {
            Some(lock_unpoisoned(&self.latest_id).clone())
        } else {
            None
        }
    }
}

fn register_default_render_notifier(
    enumerator: &DeviceEnumerator,
    signal: DefaultDeviceSignal,
) -> Option<DeviceEventRegistration> {
    let mut callbacks = DeviceEventCallbacks::new();
    callbacks.set_default_device_callback(move |direction, role, device_id| {
        if direction == Direction::Render && matches!(role, Role::Console | Role::Multimedia) {
            *lock_unpoisoned(&signal.latest_id) = device_id;
            signal.changed.store(true, Ordering::Release);
        }
    });
    enumerator.register_notification_callback(callbacks).ok()
}

fn enumerate_wasapi_render_sources() -> Result<Vec<LoopbackSourceInfo>, EmumbleError> {
    let _com = ComMtaGuard::init_mta()?;
    let enumerator = DeviceEnumerator::new().map_err(|err| {
        MediaError::BackendUnavailable(format!("wasapi DeviceEnumerator failed: {err}"))
    })?;
    let default_id = enumerator
        .get_default_device(Direction::Render)
        .ok()
        .and_then(|dev| dev.get_id().ok());

    let collection = enumerator
        .get_device_collection(Direction::Render)
        .map_err(|err| {
            MediaError::BackendUnavailable(format!("wasapi EnumAudioEndpoints failed: {err}"))
        })?;

    let mut sources = Vec::new();
    for dev_res in &collection {
        let Ok(dev) = dev_res else { continue };
        let Ok(id) = dev.get_id() else { continue };
        let name = dev.get_friendlyname().unwrap_or_else(|_| id.clone());
        let fmt = dev
            .get_device_format()
            .or_else(|_| dev.get_iaudioclient()?.get_mixformat());
        let (sample_rate_hz, channels) = match fmt {
            Ok(wf) => (
                wf.get_samplespersec().max(8_000),
                wf.get_nchannels().clamp(1, 8),
            ),
            Err(_) => (LOOPBACK_SAMPLE_RATE_HZ, LOOPBACK_CHANNELS),
        };
        let is_default = default_id.as_deref() == Some(id.as_str());
        sources.push(LoopbackSourceInfo {
            id,
            name,
            is_default,
            sample_rate_hz,
            channels,
            is_monitor: true,
        });
    }
    if !sources.is_empty() && !sources.iter().any(|s| s.is_default) {
        sources[0].is_default = true;
    }
    Ok(sources)
}

fn run_wasapi_loop(
    wasapi_cfg: WasapiLoopbackConfig,
    target_device_id: Option<String>,
    stop_flag: Arc<AtomicBool>,
    ready_tx: std::sync::mpsc::SyncSender<Result<(String, u32, u16), String>>,
    raw_tx: mpsc::Sender<RawLoopbackChunk>,
    event_tx: mpsc::Sender<LoopbackSessionEvent>,
) {
    let _com = match ComMtaGuard::init_mta() {
        Ok(guard) => guard,
        Err(err) => {
            let _ = ready_tx.send(Err(err.to_string()));
            return;
        }
    };
    let enumerator = match DeviceEnumerator::new() {
        Ok(e) => e,
        Err(err) => {
            let _ = ready_tx.send(Err(format!("wasapi DeviceEnumerator failed: {err}")));
            return;
        }
    };

    let signal = DefaultDeviceSignal::default();
    let _registration = register_default_render_notifier(&enumerator, signal.clone());

    let mut stream = match ActiveStream::open(&enumerator, target_device_id.as_deref()) {
        Ok(s) => s,
        Err(err) => {
            let _ = ready_tx.send(Err(err.to_string()));
            return;
        }
    };

    let init_rate = stream.mix_fmt.get_samplespersec().max(8_000);
    let init_ch = stream.mix_fmt.get_nchannels().clamp(1, 8);
    let _ = ready_tx.send(Ok((stream.device_id.clone(), init_rate, init_ch)));

    let follow_default = wasapi_cfg.follow_default_render_device && target_device_id.is_none();
    let mut byte_deque = VecDeque::with_capacity(16_384);

    while !stop_flag.load(Ordering::Acquire) {
        if follow_default && signal.take_changed().is_some() {
            debug!("WASAPI OnDefaultDeviceChanged received; rebinding loopback stream");
            let _ = stream.audio_client.stop_stream();
            match ActiveStream::open(&enumerator, None) {
                Ok(new_stream) => {
                    let rate = new_stream.mix_fmt.get_samplespersec().max(8_000);
                    let ch = new_stream.mix_fmt.get_nchannels().clamp(1, 8);
                    let _ = event_tx.try_send(LoopbackSessionEvent::DefaultDeviceChanged {
                        device_id: new_stream.device_id.clone(),
                        sample_rate_hz: rate,
                        channels: ch,
                    });
                    stream = new_stream;
                    byte_deque.clear();
                    continue;
                }
                Err(err) => warn!("WASAPI default-device rebind failed: {err}"),
            }
        }

        let wait_res = stream.h_event.wait_for_event(wasapi_cfg.silence_padding_ms);
        if stop_flag.load(Ordering::Acquire) {
            break;
        }
        let rate = stream.mix_fmt.get_samplespersec().max(8_000);
        let ch = stream.mix_fmt.get_nchannels().clamp(1, 8);

        if matches!(wait_res, Err(WasapiError::EventTimeout)) {
            emit_silence_chunk(&raw_tx, rate, ch, wasapi_cfg.silence_padding_ms);
            continue;
        }

        match drain_packets(&stream, &mut byte_deque, &raw_tx, rate, ch) {
            Ok(0) => emit_silence_chunk(&raw_tx, rate, ch, wasapi_cfg.silence_padding_ms),
            Ok(_) => {}
            Err(err) if is_device_invalidated(&err) => {
                let reason = format!("WASAPI endpoint invalidated: {err}");
                if !(wasapi_cfg.auto_rebind_on_invalidate || follow_default) {
                    let _ = event_tx.try_send(LoopbackSessionEvent::DeviceInvalidated { reason });
                    break;
                }
                // Rebind locally before signaling `DeviceInvalidated` so `LiveLoopbackEngine`
                // never races against this thread with a duplicate rebind.
                let _ = stream.audio_client.stop_stream();
                for _ in 0..5 {
                    if stop_flag.load(Ordering::Acquire) {
                        return;
                    }
                    thread::sleep(Duration::from_millis(10));
                }
                if stop_flag.load(Ordering::Acquire) {
                    break;
                }
                let target = if follow_default {
                    None
                } else {
                    target_device_id.as_deref()
                };
                match ActiveStream::open(&enumerator, target) {
                    Ok(new_stream) => {
                        let new_rate = new_stream.mix_fmt.get_samplespersec().max(8_000);
                        let new_ch = new_stream.mix_fmt.get_nchannels().clamp(1, 8);
                        let _ = event_tx.try_send(LoopbackSessionEvent::DefaultDeviceChanged {
                            device_id: new_stream.device_id.clone(),
                            sample_rate_hz: new_rate,
                            channels: new_ch,
                        });
                        stream = new_stream;
                        byte_deque.clear();
                    }
                    Err(_) => {
                        let _ =
                            event_tx.try_send(LoopbackSessionEvent::DeviceInvalidated { reason });
                        break;
                    }
                }
            }
            Err(err) => {
                let _ = event_tx.try_send(LoopbackSessionEvent::Error {
                    reason: format!("WASAPI capture read failed: {err}"),
                });
                break;
            }
        }
    }

    let _ = stream.audio_client.stop_stream();
}

struct ActiveStream {
    device_id: String,
    mix_fmt: WaveFormat,
    audio_client: AudioClient,
    capture_client: AudioCaptureClient,
    h_event: Handle,
}

impl ActiveStream {
    fn open(enumerator: &DeviceEnumerator, target_id: Option<&str>) -> Result<Self, MediaError> {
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

fn drain_packets(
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

fn emit_silence_chunk(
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

fn is_device_invalidated(err: &WasapiError) -> bool {
    matches!(
        err,
        WasapiError::Windows(win_err) if win_err.code() == AUDCLNT_E_DEVICE_INVALIDATED
    )
}

fn decode_bytes_to_f32(bytes: &[u8], fmt: &WaveFormat) -> Vec<f32> {
    let bits = fmt.get_bitspersample();
    match (fmt.get_subformat(), bits) {
        (Ok(SampleType::Float), 32) => decode_f32le_bytes(bytes),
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
