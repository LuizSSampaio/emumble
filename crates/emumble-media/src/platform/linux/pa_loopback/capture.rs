//! PulseAudio `.monitor` capture session coordinator and default-sink switch handling.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc as std_mpsc;
use std::thread;

use emumble_core::error::EmumbleError;
use libpulse_binding as pulse;
use pulse::context::{Context, FlagSet as ContextFlagSet, State as ContextState};
use pulse::mainloop::threaded::Mainloop;
use tokio::sync::mpsc;
use tracing::warn;

use super::devices::MainloopSignalPtr;
use super::stream::{PaCmd, open_record_stream, resolve_source_format, setup_subscription};
use crate::hal::{ActiveLoopbackSession, LoopbackSessionEvent, RawLoopbackChunk};
use crate::platform::linux::LinuxLoopbackBackendConfig;
use crate::traits::{LoopbackAudioConfig, MediaError};

const DEFAULT_MONITOR_SOURCE: &str = "@DEFAULT_MONITOR@";

struct PaSessionHandle {
    device_id: String,
    sample_rate_hz: u32,
    channels: u16,
    cmd_tx: Option<std_mpsc::Sender<PaCmd>>,
    join: Option<thread::JoinHandle<()>>,
}

impl ActiveLoopbackSession for PaSessionHandle {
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

impl Drop for PaSessionHandle {
    fn drop(&mut self) {
        if let Some(tx) = self.cmd_tx.take() {
            let _ = tx.send(PaCmd::Stop);
        }
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
    }
}

pub(super) fn start_pulseaudio_session(
    backend_cfg: &LinuxLoopbackBackendConfig,
    config: &LoopbackAudioConfig,
    raw_tx: mpsc::Sender<RawLoopbackChunk>,
    event_tx: mpsc::Sender<LoopbackSessionEvent>,
) -> Result<Box<dyn ActiveLoopbackSession>, EmumbleError> {
    let (cmd_tx, cmd_rx) = std_mpsc::channel::<PaCmd>();
    let (ready_tx, ready_rx) = std_mpsc::channel::<Result<(String, u32, u16), MediaError>>();

    let cfg = config.clone();
    let follow_default = backend_cfg.follow_default_sink && cfg.device_id.is_none();
    let cmd_tx_cb = cmd_tx.clone();

    let join = thread::Builder::new()
        .name("emumble-pa-loopback".to_owned())
        .spawn(move || {
            run_pa_loop(
                &cfg,
                follow_default,
                cmd_tx_cb,
                cmd_rx,
                ready_tx,
                raw_tx,
                event_tx,
            );
        })
        .map_err(|err| {
            MediaError::BackendUnavailable(format!("failed to spawn pulseaudio thread: {err}"))
        })?;

    match ready_rx.recv() {
        Ok(Ok((device_id, sample_rate_hz, channels))) => Ok(Box::new(PaSessionHandle {
            device_id,
            sample_rate_hz,
            channels,
            cmd_tx: Some(cmd_tx),
            join: Some(join),
        })),
        Ok(Err(err)) => {
            let _ = join.join();
            Err(err.into())
        }
        Err(_) => {
            let _ = join.join();
            Err(MediaError::BackendUnavailable(
                "pulseaudio loopback thread terminated during startup".to_owned(),
            )
            .into())
        }
    }
}

fn run_pa_loop(
    config: &LoopbackAudioConfig,
    follow_default: bool,
    cmd_tx: std_mpsc::Sender<PaCmd>,
    cmd_rx: std_mpsc::Receiver<PaCmd>,
    ready_tx: std_mpsc::Sender<Result<(String, u32, u16), MediaError>>,
    raw_tx: mpsc::Sender<RawLoopbackChunk>,
    event_tx: mpsc::Sender<LoopbackSessionEvent>,
) {
    let Some(mut mainloop) = Mainloop::new() else {
        let _ = ready_tx.send(Err(MediaError::BackendUnavailable(
            "failed to allocate pulseaudio mainloop".to_owned(),
        )));
        return;
    };
    let sig = MainloopSignalPtr::from_mainloop(&mainloop);
    let Some(ctx) = Context::new(&mainloop, "emumble-loopback") else {
        let _ = ready_tx.send(Err(MediaError::BackendUnavailable(
            "failed to allocate pulseaudio context".to_owned(),
        )));
        return;
    };
    let context = Rc::new(RefCell::new(ctx));

    context
        .borrow_mut()
        .set_state_callback(Some(Box::new(move || {
            sig.signal();
        })));

    if let Err(err) = context
        .borrow_mut()
        .connect(None, ContextFlagSet::NOFLAGS, None)
    {
        let _ = ready_tx.send(Err(MediaError::BackendUnavailable(format!(
            "pulseaudio connect failed: {err}"
        ))));
        return;
    }

    mainloop.lock();
    if let Err(err) = mainloop.start() {
        mainloop.unlock();
        let _ = ready_tx.send(Err(MediaError::BackendUnavailable(format!(
            "pulseaudio mainloop start failed: {err}"
        ))));
        return;
    }

    if !wait_context_ready(&mut mainloop, &context) {
        context.borrow_mut().set_state_callback(None);
        mainloop.unlock();
        mainloop.stop();
        let _ = ready_tx.send(Err(MediaError::BackendUnavailable(
            "pulseaudio context failed to become ready".to_owned(),
        )));
        return;
    }
    context.borrow_mut().set_state_callback(None);

    let target = config
        .device_id
        .as_deref()
        .unwrap_or(DEFAULT_MONITOR_SOURCE);
    let (mut cur_id, mut cur_rate, mut cur_ch) =
        resolve_source_format(&mut mainloop, sig, &context, target);

    setup_subscription(&mut mainloop, sig, &context, &cmd_tx);

    let mut stream = match open_record_stream(
        &mut mainloop,
        sig,
        &context,
        target,
        cur_rate,
        cur_ch,
        config.frame_duration_ms,
        &raw_tx,
        &cmd_tx,
    ) {
        Ok(s) => Some(s),
        Err(err) => {
            context.borrow_mut().disconnect();
            mainloop.unlock();
            mainloop.stop();
            let _ = ready_tx.send(Err(err));
            return;
        }
    };
    mainloop.unlock();

    let _ = ready_tx.send(Ok((cur_id.clone(), cur_rate, cur_ch)));

    while let Ok(cmd) = cmd_rx.recv() {
        match cmd {
            PaCmd::Stop => break,
            PaCmd::CheckRoute => {
                if !follow_default {
                    continue;
                }
                mainloop.lock();
                let (new_id, new_rate, new_ch) =
                    resolve_source_format(&mut mainloop, sig, &context, target);
                if new_id != cur_id || new_rate != cur_rate || new_ch != cur_ch {
                    cur_id = new_id.clone();
                    cur_rate = new_rate;
                    cur_ch = new_ch;
                    let _ = event_tx.try_send(LoopbackSessionEvent::DefaultDeviceChanged {
                        device_id: new_id,
                        sample_rate_hz: new_rate,
                        channels: new_ch,
                    });
                    if let Some(s) = stream.take() {
                        let _ = s.borrow_mut().disconnect();
                    }
                    match open_record_stream(
                        &mut mainloop,
                        sig,
                        &context,
                        target,
                        new_rate,
                        new_ch,
                        config.frame_duration_ms,
                        &raw_tx,
                        &cmd_tx,
                    ) {
                        Ok(s) => stream = Some(s),
                        Err(err) => {
                            warn!("pulseaudio rebind after default sink switch failed: {err}")
                        }
                    }
                }
                mainloop.unlock();
            }
            PaCmd::StreamFailed => {
                let _ = event_tx.try_send(LoopbackSessionEvent::DeviceInvalidated {
                    reason: "pulseaudio capture stream failed/terminated".to_owned(),
                });
            }
        }
    }

    mainloop.lock();
    if let Some(s) = stream.take() {
        s.borrow_mut().set_read_callback(None);
        s.borrow_mut().set_state_callback(None);
        let _ = s.borrow_mut().disconnect();
    }
    context.borrow_mut().set_subscribe_callback(None);
    context.borrow_mut().disconnect();
    mainloop.unlock();
    mainloop.stop();
}

fn wait_context_ready(mainloop: &mut Mainloop, context: &Rc<RefCell<Context>>) -> bool {
    loop {
        match context.borrow().get_state() {
            ContextState::Ready => return true,
            ContextState::Failed | ContextState::Terminated => return false,
            _ => mainloop.wait(),
        }
    }
}
