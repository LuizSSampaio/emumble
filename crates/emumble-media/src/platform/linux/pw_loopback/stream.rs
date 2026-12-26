//! PipeWire `stream.capture.sink = "true"` monitor capture stream on a dedicated MainLoop thread.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc as std_mpsc;
use std::thread;

use emumble_core::error::EmumbleError;
use pipewire as pw;
use pw::properties::properties;
use pw::spa;
use pw::spa::pod::Pod;
use pw::stream::{StreamFlags, StreamState};
use tokio::sync::mpsc;
use tracing::{debug, warn};

use super::format::{
    StreamUserData, handle_param_changed, handle_process, serialize_f32le_enum_format_pod,
};
use crate::hal::{ActiveLoopbackSession, LoopbackSessionEvent, RawLoopbackChunk};
use crate::platform::linux::LinuxLoopbackBackendConfig;
use crate::traits::{LOOPBACK_CHANNELS, LOOPBACK_SAMPLE_RATE_HZ, LoopbackAudioConfig, MediaError};

const TARGET_OBJECT_KEY: &str = "target.object";

pub(super) struct PipeWireLoopbackSession {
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

pub(super) fn start_pipewire_session(
    backend_cfg: &LinuxLoopbackBackendConfig,
    config: &LoopbackAudioConfig,
    raw_tx: mpsc::Sender<RawLoopbackChunk>,
    event_tx: mpsc::Sender<LoopbackSessionEvent>,
) -> Result<Box<dyn ActiveLoopbackSession>, EmumbleError> {
    let (stop_tx, stop_rx) = pw::channel::channel::<()>();
    let (ready_tx, ready_rx) = std_mpsc::channel::<Result<(String, u32, u16), MediaError>>();

    let cfg = config.clone();
    let follow_default = backend_cfg.follow_default_sink && cfg.device_id.is_none();
    let exclude_note = backend_cfg.exclude_emumble_node;

    let join = thread::Builder::new()
        .name("emumble-pw-loopback".to_owned())
        .spawn(move || {
            run_pw_loop(
                &cfg,
                follow_default,
                exclude_note,
                stop_rx,
                ready_tx,
                raw_tx,
                event_tx,
            );
        })
        .map_err(|err| {
            MediaError::BackendUnavailable(format!("failed to spawn pipewire thread: {err}"))
        })?;

    match ready_rx.recv() {
        Ok(Ok((device_id, sample_rate_hz, channels))) => Ok(Box::new(PipeWireLoopbackSession {
            device_id,
            sample_rate_hz,
            channels,
            stop_tx: Some(stop_tx),
            join: Some(join),
        })),
        Ok(Err(err)) => {
            let _ = join.join();
            Err(err.into())
        }
        Err(_) => {
            let _ = join.join();
            Err(MediaError::BackendUnavailable(
                "pipewire loopback thread terminated during startup".to_owned(),
            )
            .into())
        }
    }
}

fn run_pw_loop(
    config: &LoopbackAudioConfig,
    follow_default: bool,
    exclude_emumble: bool,
    stop_rx: pw::channel::Receiver<()>,
    ready_tx: std_mpsc::Sender<Result<(String, u32, u16), MediaError>>,
    raw_tx: mpsc::Sender<RawLoopbackChunk>,
    event_tx: mpsc::Sender<LoopbackSessionEvent>,
) {
    pw::init();

    let mainloop = match pw::main_loop::MainLoopRc::new(None) {
        Ok(ml) => ml,
        Err(err) => {
            let _ = ready_tx.send(Err(MediaError::BackendUnavailable(format!(
                "pipewire mainloop failed: {err}"
            ))));
            return;
        }
    };
    let context = match pw::context::ContextRc::new(&mainloop, None) {
        Ok(ctx) => ctx,
        Err(err) => {
            let _ = ready_tx.send(Err(MediaError::BackendUnavailable(format!(
                "pipewire context failed: {err}"
            ))));
            return;
        }
    };
    let core = match context.connect_rc(None) {
        Ok(core) => core,
        Err(err) => {
            let _ = ready_tx.send(Err(MediaError::BackendUnavailable(format!(
                "pipewire connect failed: {err}"
            ))));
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
            "PipeWire sink monitor capture active; sink .monitor captures post-mix audio (isolate emumble playback via LoopbackExclusionStrategy)"
        );
    }

    let stream = match pw::stream::StreamBox::new(&core, "emumble-loopback", props) {
        Ok(s) => s,
        Err(err) => {
            let _ = ready_tx.send(Err(MediaError::BackendUnavailable(format!(
                "pipewire stream create failed: {err}"
            ))));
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
            let _ = ready_tx.send(Err(MediaError::BackendUnavailable(format!(
                "pipewire listener registration failed: {err}"
            ))));
            return;
        }
    };

    let pod_bytes = match serialize_f32le_enum_format_pod() {
        Ok(b) => b,
        Err(err) => {
            let _ = ready_tx.send(Err(err));
            return;
        }
    };
    let Some(pod) = Pod::from_bytes(&pod_bytes) else {
        let _ = ready_tx.send(Err(MediaError::BackendUnavailable(
            "invalid pipewire audio format pod".to_owned(),
        )));
        return;
    };
    let mut params = [pod];

    if let Err(err) = stream.connect(
        spa::utils::Direction::Input,
        None,
        StreamFlags::AUTOCONNECT | StreamFlags::MAP_BUFFERS | StreamFlags::RT_PROCESS,
        &mut params,
    ) {
        let _ = ready_tx.send(Err(MediaError::BackendUnavailable(format!(
            "pipewire stream connect failed: {err}"
        ))));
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
