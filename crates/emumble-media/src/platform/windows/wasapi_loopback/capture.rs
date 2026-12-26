//! WASAPI loopback enumeration, capture worker loop, and dynamic rebind logic.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc as std_mpsc};
use std::thread;
use std::time::Duration;

use emumble_core::error::EmumbleError;
use tokio::sync::mpsc;
use tracing::{debug, warn};
use wasapi::{DeviceEnumerator, Direction, WasapiError};

use super::notify::{ComGuard, DefaultDeviceSignal, register_default_render_notifier};
use super::stream::{ActiveStream, drain_packets, emit_silence_chunk, is_device_invalidated};
use crate::hal::{ActiveLoopbackSession, LoopbackSessionEvent, RawLoopbackChunk};
use crate::platform::windows::WasapiLoopbackConfig;
use crate::traits::{
    LOOPBACK_CHANNELS, LOOPBACK_SAMPLE_RATE_HZ, LoopbackAudioConfig, LoopbackSourceInfo, MediaError,
};

struct WasapiSessionHandle {
    device_id: String,
    sample_rate_hz: u32,
    channels: u16,
    stop_flag: Arc<AtomicBool>,
    join: Option<thread::JoinHandle<()>>,
}

impl ActiveLoopbackSession for WasapiSessionHandle {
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

impl Drop for WasapiSessionHandle {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

/// Enumerates active Windows render endpoints as loopback monitor sources.
pub(super) fn enumerate_wasapi_render_sources() -> Result<Vec<LoopbackSourceInfo>, EmumbleError> {
    let _com = ComGuard::init_mta()?;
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

pub(super) fn start_wasapi_session(
    wasapi_cfg: WasapiLoopbackConfig,
    config: &LoopbackAudioConfig,
    raw_tx: mpsc::Sender<RawLoopbackChunk>,
    event_tx: mpsc::Sender<LoopbackSessionEvent>,
) -> Result<Box<dyn ActiveLoopbackSession>, EmumbleError> {
    let (ready_tx, ready_rx) = std_mpsc::channel::<Result<(String, u32, u16), MediaError>>();
    let stop_flag = Arc::new(AtomicBool::new(false));
    let worker_stop = Arc::clone(&stop_flag);
    let target_device_id = config.device_id.clone();

    let join = thread::Builder::new()
        .name("emumble-wasapi-loopback".to_owned())
        .spawn(move || {
            run_wasapi_loop(
                wasapi_cfg,
                target_device_id,
                worker_stop,
                ready_tx,
                raw_tx,
                event_tx,
            );
        })
        .map_err(|err| {
            MediaError::BackendUnavailable(format!("failed to spawn wasapi loopback thread: {err}"))
        })?;

    match ready_rx.recv() {
        Ok(Ok((device_id, sample_rate_hz, channels))) => Ok(Box::new(WasapiSessionHandle {
            device_id,
            sample_rate_hz,
            channels,
            stop_flag,
            join: Some(join),
        })),
        Ok(Err(err)) => {
            let _ = join.join();
            Err(err.into())
        }
        Err(_) => {
            let _ = join.join();
            Err(MediaError::BackendUnavailable(
                "wasapi loopback thread terminated during startup".to_owned(),
            )
            .into())
        }
    }
}

fn run_wasapi_loop(
    wasapi_cfg: WasapiLoopbackConfig,
    target_device_id: Option<String>,
    stop_flag: Arc<AtomicBool>,
    ready_tx: std_mpsc::Sender<Result<(String, u32, u16), MediaError>>,
    raw_tx: mpsc::Sender<RawLoopbackChunk>,
    event_tx: mpsc::Sender<LoopbackSessionEvent>,
) {
    let _com = match ComGuard::init_mta() {
        Ok(guard) => guard,
        Err(err) => {
            let _ = ready_tx.send(Err(err));
            return;
        }
    };
    let enumerator = match DeviceEnumerator::new() {
        Ok(e) => e,
        Err(err) => {
            let _ = ready_tx.send(Err(MediaError::BackendUnavailable(format!(
                "wasapi DeviceEnumerator failed: {err}"
            ))));
            return;
        }
    };

    let signal = DefaultDeviceSignal::new();
    let _registration = register_default_render_notifier(&enumerator, signal.clone());

    let mut stream = match ActiveStream::open(&enumerator, target_device_id.as_deref()) {
        Ok(s) => s,
        Err(err) => {
            let _ = ready_tx.send(Err(err));
            return;
        }
    };

    let init_rate = stream.mix_fmt.get_samplespersec().max(8_000);
    let init_ch = stream.mix_fmt.get_nchannels().clamp(1, 8);
    let _ = ready_tx.send(Ok((stream.device_id.clone(), init_rate, init_ch)));

    let follow_default = wasapi_cfg.follow_default_render_device && target_device_id.is_none();
    let mut byte_deque = VecDeque::with_capacity(16_384);

    while !stop_flag.load(Ordering::Acquire) {
        if follow_default && let Some(_new_id) = signal.take_changed() {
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
                let _ = event_tx.try_send(LoopbackSessionEvent::DeviceInvalidated {
                    reason: format!("WASAPI endpoint invalidated: {err}"),
                });
                if !(wasapi_cfg.auto_rebind_on_invalidate || follow_default) {
                    break;
                }
                let _ = stream.audio_client.stop_stream();
                thread::sleep(Duration::from_millis(50));
                let target = if follow_default {
                    None
                } else {
                    target_device_id.as_deref()
                };
                if let Ok(new_stream) = ActiveStream::open(&enumerator, target) {
                    let new_rate = new_stream.mix_fmt.get_samplespersec().max(8_000);
                    let new_ch = new_stream.mix_fmt.get_nchannels().clamp(1, 8);
                    let _ = event_tx.try_send(LoopbackSessionEvent::DefaultDeviceChanged {
                        device_id: new_stream.device_id.clone(),
                        sample_rate_hz: new_rate,
                        channels: new_ch,
                    });
                    stream = new_stream;
                    byte_deque.clear();
                } else {
                    emit_silence_chunk(&raw_tx, rate, ch, wasapi_cfg.silence_padding_ms);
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
