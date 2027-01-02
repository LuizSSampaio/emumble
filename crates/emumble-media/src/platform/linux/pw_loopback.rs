//! Linux PipeWire sink `.monitor` loopback capture HAL.
//!
//! PipeWire sink `.monitor` capture (`stream.capture.sink = "true"`) captures the **post-mix**
//! output of the target sink. To avoid echoing Mumble voice playback back into desktop loopback,
//! `emumble-audio` tags its playback streams with `application.name = "emumble"` and
//! `media.role = "Communication"` so WirePlumber policy or a virtual null-sink can isolate them,
//! and local loopback capture is never fed into `emumble-audio`'s `AuxiliaryAudioTrack` path.

mod devices;

use std::cell::Cell;
use std::io::Cursor;
use std::rc::Rc;
use std::thread;

use emumble_core::error::EmumbleError;
use pipewire as pw;
use pw::properties::properties;
use pw::spa;
use pw::spa::param::format::{MediaSubtype, MediaType};
use pw::spa::param::format_utils;
use pw::spa::pod::Pod;
use pw::stream::{StreamFlags, StreamState};
use tokio::sync::mpsc;
use tracing::{debug, warn};

use crate::hal::{ActiveLoopbackSession, LoopbackHal, LoopbackSessionEvent, RawLoopbackChunk};
use crate::platform::LoopbackBackendKind;
use crate::platform::linux::LinuxLoopbackBackendConfig;
use crate::platform::session::{decode_f32le_bytes, spawn_with_ready};
use crate::traits::{
    LOOPBACK_CHANNELS, LOOPBACK_SAMPLE_RATE_HZ, LoopbackAudioConfig, LoopbackSourceInfo, MediaError,
};

const TARGET_OBJECT_KEY: &str = "target.object";

/// PipeWire monitor [`LoopbackHal`] implementation.
#[derive(Debug, Clone, Default)]
pub struct PipeWireLoopbackHal {
    config: LinuxLoopbackBackendConfig,
}

impl PipeWireLoopbackHal {
    /// Creates a new PipeWire loopback HAL with the supplied configuration.
    pub fn new(config: LinuxLoopbackBackendConfig) -> Self {
        Self { config }
    }

    /// Returns the Linux loopback backend configuration.
    pub fn config(&self) -> &LinuxLoopbackBackendConfig {
        &self.config
    }
}

impl LoopbackHal for PipeWireLoopbackHal {
    fn backend_kind(&self) -> LoopbackBackendKind {
        LoopbackBackendKind::PipeWireMonitor
    }

    fn enumerate_sources(&self) -> Result<Vec<LoopbackSourceInfo>, EmumbleError> {
        devices::enumerate_pipewire_sinks()
    }

    fn start_session(
        &self,
        config: &LoopbackAudioConfig,
        raw_tx: mpsc::Sender<RawLoopbackChunk>,
        event_tx: mpsc::Sender<LoopbackSessionEvent>,
    ) -> Result<Box<dyn ActiveLoopbackSession>, EmumbleError> {
        config.validate()?;
        let (stop_tx, stop_rx) = pw::channel::channel::<()>();
        let cfg = config.clone();
        let follow_default = self.config.follow_default_sink && cfg.device_id.is_none();
        let exclude_emumble = self.config.exclude_emumble_node;

        let ((device_id, sample_rate_hz, channels), join) = spawn_with_ready(
            "emumble-pw-loopback",
            "pipewire loopback",
            move |ready_tx| {
                run_pw_loop(
                    &cfg,
                    follow_default,
                    exclude_emumble,
                    stop_rx,
                    ready_tx,
                    raw_tx,
                    event_tx,
                );
            },
        )?;

        Ok(Box::new(PipeWireLoopbackSession {
            device_id,
            sample_rate_hz,
            channels,
            stop_tx: Some(stop_tx),
            join: Some(join),
        }))
    }
}

struct PipeWireLoopbackSession {
    device_id: String,
    sample_rate_hz: u32,
    channels: u16,
    stop_tx: Option<pw::channel::Sender<()>>,
    join: Option<thread::JoinHandle<()>>,
}

impl ActiveLoopbackSession for PipeWireLoopbackSession {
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

impl Drop for PipeWireLoopbackSession {
    fn drop(&mut self) {
        if let Some(tx) = self.stop_tx.take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

struct StreamUserData {
    rate_hz: u32,
    channels: u16,
    raw_tx: mpsc::Sender<RawLoopbackChunk>,
    event_tx: mpsc::Sender<LoopbackSessionEvent>,
}

fn run_pw_loop(
    config: &LoopbackAudioConfig,
    follow_default: bool,
    exclude_emumble: bool,
    stop_rx: pw::channel::Receiver<()>,
    ready_tx: std::sync::mpsc::SyncSender<Result<(String, u32, u16), String>>,
    raw_tx: mpsc::Sender<RawLoopbackChunk>,
    event_tx: mpsc::Sender<LoopbackSessionEvent>,
) {
    pw::init();

    let mainloop = match pw::main_loop::MainLoopRc::new(None) {
        Ok(ml) => ml,
        Err(err) => {
            let _ = ready_tx.send(Err(format!("pipewire mainloop failed: {err}")));
            return;
        }
    };
    let context = match pw::context::ContextRc::new(&mainloop, None) {
        Ok(ctx) => ctx,
        Err(err) => {
            let _ = ready_tx.send(Err(format!("pipewire context failed: {err}")));
            return;
        }
    };
    let core = match context.connect_rc(None) {
        Ok(core) => core,
        Err(err) => {
            let _ = ready_tx.send(Err(format!("pipewire connect failed: {err}")));
            return;
        }
    };

    let mut props = properties! {
        *pw::keys::MEDIA_TYPE => "Audio",
        *pw::keys::MEDIA_CATEGORY => "Capture",
        *pw::keys::MEDIA_ROLE => "Communication",
        *pw::keys::APP_NAME => "emumble",
        *pw::keys::STREAM_CAPTURE_SINK => "true",
    };
    if let Some(target) = &config.device_id {
        props.insert(TARGET_OBJECT_KEY, target.as_str());
    }
    if !follow_default {
        props.insert(*pw::keys::NODE_DONT_RECONNECT, "true");
    }
    if exclude_emumble {
        debug!(
            "PipeWire sink monitor capture active; sink .monitor captures post-mix audio (isolate emumble playback via virtual null-sink or policy)"
        );
    }

    let stream = match pw::stream::StreamBox::new(&core, "emumble-loopback", props) {
        Ok(s) => s,
        Err(err) => {
            let _ = ready_tx.send(Err(format!("pipewire stream create failed: {err}")));
            return;
        }
    };

    let user_data = StreamUserData {
        rate_hz: LOOPBACK_SAMPLE_RATE_HZ,
        channels: LOOPBACK_CHANNELS,
        raw_tx,
        event_tx: event_tx.clone(),
    };

    let stopped = Rc::new(Cell::new(false));
    let _stop_listener = stop_rx.attach(mainloop.loop_(), {
        let mainloop = mainloop.clone();
        let stopped = Rc::clone(&stopped);
        move |_| {
            stopped.set(true);
            mainloop.quit();
        }
    });

    let _listener = match stream
        .add_local_listener_with_user_data(user_data)
        .state_changed({
            let event_tx = event_tx.clone();
            move |_stream, _data, _old, new| {
                if let StreamState::Error(msg) = new {
                    warn!(error = %msg, "pipewire loopback stream error");
                    let _ = event_tx.try_send(LoopbackSessionEvent::Error { reason: msg });
                }
            }
        })
        .param_changed(|_stream, data, id, param| handle_param_changed(data, id, param))
        .process(handle_process)
        .register()
    {
        Ok(l) => l,
        Err(err) => {
            let _ = ready_tx.send(Err(format!("pipewire listener registration failed: {err}")));
            return;
        }
    };

    let pod_bytes = match serialize_f32le_enum_format_pod() {
        Ok(b) => b,
        Err(err) => {
            let _ = ready_tx.send(Err(err.to_string()));
            return;
        }
    };
    let Some(pod) = Pod::from_bytes(&pod_bytes) else {
        let _ = ready_tx.send(Err("invalid pipewire audio format pod".to_owned()));
        return;
    };
    let mut params = [pod];

    if let Err(err) = stream.connect(
        spa::utils::Direction::Input,
        None,
        StreamFlags::AUTOCONNECT | StreamFlags::MAP_BUFFERS | StreamFlags::RT_PROCESS,
        &mut params,
    ) {
        let _ = ready_tx.send(Err(format!("pipewire stream connect failed: {err}")));
        return;
    }

    let resolved_id = config
        .device_id
        .clone()
        .unwrap_or_else(|| "@DEFAULT_SINK@.monitor".to_owned());
    let _ = ready_tx.send(Ok((
        resolved_id,
        LOOPBACK_SAMPLE_RATE_HZ,
        LOOPBACK_CHANNELS,
    )));

    while !stopped.get() {
        mainloop.run();
    }
}

fn serialize_f32le_enum_format_pod() -> Result<Vec<u8>, MediaError> {
    let mut audio_info = spa::param::audio::AudioInfoRaw::new();
    audio_info.set_format(spa::param::audio::AudioFormat::F32LE);
    let obj = spa::pod::Object {
        type_: spa::utils::SpaTypes::ObjectParamFormat.as_raw(),
        id: spa::param::ParamType::EnumFormat.as_raw(),
        properties: audio_info.into(),
    };
    let (cursor, _) = spa::pod::serialize::PodSerializer::serialize(
        Cursor::new(Vec::new()),
        &spa::pod::Value::Object(obj),
    )
    .map_err(|_| {
        MediaError::BackendUnavailable("failed to serialize pipewire audio format pod".to_owned())
    })?;
    Ok(cursor.into_inner())
}

fn handle_param_changed(data: &mut StreamUserData, id: u32, param: Option<&Pod>) {
    let Some(param) = param else {
        return;
    };
    if id != spa::param::ParamType::Format.as_raw() {
        return;
    }
    let Ok((media_type, media_subtype)) = format_utils::parse_format(param) else {
        return;
    };
    if media_type != MediaType::Audio || media_subtype != MediaSubtype::Raw {
        return;
    }
    let mut info = spa::param::audio::AudioInfoRaw::new();
    if info.parse(param).is_ok() {
        let rate = info.rate().max(8_000);
        let ch = (info.channels().max(1) as u16).min(8);
        if rate != data.rate_hz || ch != data.channels {
            data.rate_hz = rate;
            data.channels = ch;
            let _ = data.event_tx.try_send(LoopbackSessionEvent::FormatChanged {
                sample_rate_hz: rate,
                channels: ch,
            });
        }
    }
}

fn handle_process(stream: &pw::stream::Stream, data: &mut StreamUserData) {
    let Some(mut buffer) = stream.dequeue_buffer() else {
        return;
    };
    let datas = buffer.datas_mut();
    if datas.is_empty() {
        return;
    }
    let buf_data = &mut datas[0];
    let chunk_size = buf_data.chunk().size() as usize;
    let chunk_offset = buf_data.chunk().offset() as usize;
    let Some(bytes) = buf_data.data() else {
        return;
    };
    let Some(end) = chunk_offset.checked_add(chunk_size) else {
        return;
    };
    if end > bytes.len() || chunk_size < 4 {
        return;
    }
    let samples = decode_f32le_bytes(&bytes[chunk_offset..end]);
    if samples.is_empty() {
        return;
    }
    let _ = data.raw_tx.try_send(RawLoopbackChunk {
        samples_interleaved: samples,
        sample_rate_hz: data.rate_hz,
        channels: data.channels,
        is_silent: false,
    });
}
