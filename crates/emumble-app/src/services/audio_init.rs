//! Initialization, telemetry bridging, and stream lifecycle helpers for
//! [`LiveAudioEngine`] inside [`super::live::LiveServices`].

mod dto;

use std::sync::{Arc, Mutex, OnceLock};

use emumble_audio::{
    AudioEngine, AudioEngineHealth, AudioHal, AudioMeterSnapshot, AudioMixerSnapshot,
    AudioStreamConfig, AudioTelemetryListener, LiveAudioEngine,
};
use emumble_core::config::AudioSettings;
use emumble_core::{
    AppEvent, AudioEngineHealthDto, AudioMeterDto, AudioMixerTelemetryDto, ConfigStore,
    EmumbleError, NoticeLevel, PttRegistrationStatusDto, UiWaker,
};
use emumble_mumble::LiveMumbleClient;
use tokio::sync::mpsc;

pub use dto::{
    audio_settings_to_dsp_params, device_info_to_dto, health_to_dto, mixer_to_dto,
    snapshot_engine_health,
};

use super::audio_bridge::MumbleAudioBridge;
use super::ptt::{PttController, ShortcutHost};

struct AudioTelemetryBridge {
    engine_slot: OnceLock<Arc<LiveAudioEngine>>,
    event_tx: mpsc::UnboundedSender<AppEvent>,
    waker: Arc<dyn UiWaker>,
    stream_open_error: Arc<Mutex<Option<String>>>,
    last_meter: Mutex<Option<AudioMeterDto>>,
    last_mixer: Mutex<Option<AudioMixerTelemetryDto>>,
    last_health: Mutex<Option<AudioEngineHealthDto>>,
}

impl AudioTelemetryBridge {
    fn new(
        event_tx: mpsc::UnboundedSender<AppEvent>,
        waker: Arc<dyn UiWaker>,
        stream_open_error: Arc<Mutex<Option<String>>>,
    ) -> Self {
        Self {
            engine_slot: OnceLock::new(),
            event_tx,
            waker,
            stream_open_error,
            last_meter: Mutex::new(None),
            last_mixer: Mutex::new(None),
            last_health: Mutex::new(None),
        }
    }

    fn attach_engine(&self, engine: Arc<LiveAudioEngine>) {
        let _ = self.engine_slot.set(engine);
    }

    fn emit(&self, event: AppEvent) {
        let _ = self.event_tx.send(event);
        self.waker.wake();
    }

    fn emit_if_changed<T: Clone + PartialEq>(
        &self,
        last: &Mutex<Option<T>>,
        next: T,
        event: impl FnOnce(T) -> AppEvent,
    ) {
        let mut guard = last.lock().unwrap_or_else(|e| e.into_inner());
        if guard.as_ref() == Some(&next) {
            return;
        }
        *guard = Some(next.clone());
        drop(guard);
        self.emit(event(next));
    }
}

/// Applies sticky stream-open errors to `health` unless both streams are active.
pub(super) fn normalize_audio_health(
    health: &mut AudioEngineHealthDto,
    open_error: &mut Option<String>,
) {
    if health.capture_active && health.playback_active {
        *open_error = None;
    } else if let Some(err_msg) = open_error.as_ref() {
        health.degraded = true;
        if health.last_error.is_none() {
            health.last_error = Some(err_msg.clone());
        }
    }
}

impl AudioTelemetryListener for AudioTelemetryBridge {
    fn on_meter(&self, meter: AudioMeterSnapshot) {
        let (vad_open, ptt_active, limiter_engaged) = self
            .engine_slot
            .get()
            .map(|engine| {
                let cap = engine.capture_status();
                let pb = engine.playback_status();
                (cap.vad_open, cap.ptt_active, pb.limiter_engaged)
            })
            .unwrap_or((false, false, false));

        let dto = AudioMeterDto::from_linear(
            meter.input_rms,
            meter.input_peak,
            meter.output_rms,
            meter.output_peak,
            meter.transmitting,
            vad_open,
            ptt_active,
            limiter_engaged,
        );
        self.emit_if_changed(&self.last_meter, dto, AppEvent::AudioMeterUpdated);
    }

    fn on_mixer(&self, mixer: AudioMixerSnapshot) {
        self.emit_if_changed(
            &self.last_mixer,
            mixer_to_dto(mixer),
            AppEvent::AudioMixerUpdated,
        );
    }

    fn on_health(&self, status: AudioEngineHealth) {
        let mut dto = health_to_dto(status);
        {
            let mut open_err = self
                .stream_open_error
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            normalize_audio_health(&mut dto, &mut open_err);
        }
        self.emit_if_changed(&self.last_health, dto, AppEvent::AudioHealthUpdated);
    }
}

/// Applies DSP and master gain settings to `engine` without opening hardware streams.
pub fn apply_settings_to_engine(
    engine: &dyn AudioEngine,
    settings: &AudioSettings,
) -> Result<(), EmumbleError> {
    engine.configure_dsp(audio_settings_to_dsp_params(settings))?;
    engine.set_master_gain(settings.master_output_gain)
}

/// Bundled live audio engine, Mumble PCM bridge, and PTT controller.
pub struct LiveAudioBundle {
    pub engine: Arc<LiveAudioEngine>,
    pub bridge: Arc<MumbleAudioBridge>,
    pub ptt: Arc<PttController>,
    pub stream_open_error: Arc<Mutex<Option<String>>>,
}

/// Constructs [`LiveAudioEngine`], [`MumbleAudioBridge`], and [`PttController`] without
/// eagerly opening OS audio hardware.
pub fn build_live_audio(
    mumble: Arc<LiveMumbleClient>,
    config_store: Option<Arc<Mutex<ConfigStore>>>,
    event_tx: mpsc::UnboundedSender<AppEvent>,
    waker: Arc<dyn UiWaker>,
    settings: &AudioSettings,
    hal: Option<Arc<dyn AudioHal>>,
    shortcut_host: Arc<dyn ShortcutHost>,
) -> Result<LiveAudioBundle, EmumbleError> {
    let bridge = Arc::new(MumbleAudioBridge::new(
        mumble,
        config_store,
        settings.opus_frame_ms,
    ));
    let stream_open_error = Arc::new(Mutex::new(None));
    let telemetry = Arc::new(AudioTelemetryBridge::new(
        event_tx.clone(),
        Arc::clone(&waker),
        Arc::clone(&stream_open_error),
    ));

    let base_engine = match hal {
        Some(custom_hal) => LiveAudioEngine::with_hal(custom_hal),
        None => LiveAudioEngine::new()?,
    };
    let engine = Arc::new(
        base_engine
            .with_playback_source(Arc::clone(&bridge) as _)
            .with_capture_sink(Arc::clone(&bridge) as _)
            .with_telemetry_listener(Arc::clone(&telemetry) as _),
    );
    bridge.attach_engine(Arc::clone(&engine));
    telemetry.attach_engine(Arc::clone(&engine));
    apply_settings_to_engine(&*engine, settings)?;

    let engine_dyn: Arc<dyn AudioEngine> = engine.clone();
    let ptt_tx = event_tx;
    let ptt_waker = waker;
    let ptt = Arc::new(PttController::new(
        shortcut_host,
        engine_dyn,
        Arc::new(move |status| {
            let notice = match &status {
                PttRegistrationStatusDto::PortalDenied { shortcut, reason } => Some((
                    NoticeLevel::Warning,
                    format!(
                        "Global PTT shortcut '{shortcut}' permission denied ({reason}); using in-window fallback."
                    ),
                )),
                PttRegistrationStatusDto::Error { shortcut, reason } => Some((
                    NoticeLevel::Warning,
                    format!(
                        "Global PTT shortcut '{shortcut}' registration error ({reason}); using in-window fallback."
                    ),
                )),
                _ => None,
            };
            let _ = ptt_tx.send(AppEvent::PttStatusChanged(status));
            if let Some((level, message)) = notice {
                let _ = ptt_tx.send(AppEvent::Notification { level, message });
            }
            ptt_waker.wake();
        }),
    ));

    Ok(LiveAudioBundle {
        engine,
        bridge,
        ptt,
        stream_open_error,
    })
}

/// Starts capture and playback streams using `settings`, returning updated health and an
/// optional degradation warning if hardware is missing or unavailable.
pub fn start_streams_for_settings(
    engine: &LiveAudioEngine,
    settings: &AudioSettings,
    stream_open_error: &Mutex<Option<String>>,
) -> (AudioEngineHealthDto, Option<String>) {
    *stream_open_error.lock().unwrap_or_else(|e| e.into_inner()) = None;

    let mut cap_cfg = AudioStreamConfig::default_capture();
    cap_cfg.device_id = settings.input_device_id.clone();
    let mut pb_cfg = AudioStreamConfig::default_playback();
    pb_cfg.device_id = settings.output_device_id.clone();

    let mut errors = Vec::new();
    if let Err(err) = engine.start_capture(cap_cfg) {
        errors.push(format!("input: {err}"));
    }
    if let Err(err) = engine.start_playback(pb_cfg) {
        errors.push(format!("output: {err}"));
    }

    let joined = (!errors.is_empty()).then(|| errors.join("; "));
    *stream_open_error.lock().unwrap_or_else(|e| e.into_inner()) = joined.clone();
    let mut health = health_to_dto(engine.health_snapshot());
    match joined {
        None => (health, None),
        Some(joined) => {
            health.degraded = true;
            health.last_error = Some(joined.clone());
            let warning =
                format!("Audio hardware unavailable ({joined}); voice will stay degraded.");
            (health, Some(warning))
        }
    }
}

/// Stops active capture and playback streams and returns the resulting health snapshot.
pub fn stop_streams(
    engine: &LiveAudioEngine,
    stream_open_error: &Mutex<Option<String>>,
) -> AudioEngineHealthDto {
    *stream_open_error.lock().unwrap_or_else(|e| e.into_inner()) = None;
    let _ = engine.stop_capture();
    let _ = engine.stop_playback();
    health_to_dto(engine.health_snapshot())
}
