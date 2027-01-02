//! Linux PulseAudio `.monitor` loopback capture HAL (`libpulse-binding 2.30`).

mod devices;

use std::cell::RefCell;
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::mpsc as std_mpsc;
use std::thread;

use emumble_core::error::EmumbleError;
use libpulse_binding as pulse;
use pulse::callbacks::ListResult;
use pulse::context::subscribe::{Facility, InterestMaskSet, Operation as SubOperation};
use pulse::context::{Context, FlagSet as ContextFlagSet, State as ContextState};
use pulse::def::BufferAttr;
use pulse::mainloop::api::{Mainloop as MainloopTrait, MainloopInnerType};
use pulse::mainloop::threaded::Mainloop;
use pulse::operation::State as OpState;
use pulse::sample::{Format, Spec};
use pulse::stream::{FlagSet as StreamFlagSet, PeekResult, State as StreamState, Stream};
use tokio::sync::mpsc;
use tracing::warn;

use crate::hal::{ActiveLoopbackSession, LoopbackHal, LoopbackSessionEvent, RawLoopbackChunk};
use crate::platform::LoopbackBackendKind;
use crate::platform::linux::LinuxLoopbackBackendConfig;
use crate::platform::session::{decode_f32le_bytes, spawn_with_ready};
use crate::traits::{
    LOOPBACK_CHANNELS, LOOPBACK_SAMPLE_RATE_HZ, LoopbackAudioConfig, LoopbackSourceInfo, MediaError,
};

const DEFAULT_MONITOR_SOURCE: &str = "@DEFAULT_MONITOR@";

#[cfg(target_os = "linux")]
unsafe extern "C" {
    fn pa_threaded_mainloop_signal(m: *mut c_void, wait_for_accept: i32);
}

/// Thread-safe handle to signal a PulseAudio threaded mainloop without aliasing `&mut Mainloop`.
#[cfg(target_os = "linux")]
#[derive(Clone, Copy)]
struct MainloopSignalPtr(*mut c_void);

#[cfg(target_os = "linux")]
unsafe impl Send for MainloopSignalPtr {}
#[cfg(target_os = "linux")]
unsafe impl Sync for MainloopSignalPtr {}

#[cfg(target_os = "linux")]
impl MainloopSignalPtr {
    fn from_mainloop(ml: &Mainloop) -> Self {
        Self(ml.inner().get_ptr().cast())
    }

    #[inline]
    fn signal(self) {
        unsafe { pa_threaded_mainloop_signal(self.0, 0) };
    }
}

enum PaCmd {
    CheckRoute,
    StreamFailed,
    Stop,
}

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

/// PulseAudio monitor [`LoopbackHal`] implementation.
#[derive(Debug, Clone, Default)]
pub struct PulseAudioLoopbackHal {
    config: LinuxLoopbackBackendConfig,
}

impl PulseAudioLoopbackHal {
    /// Creates a new PulseAudio loopback HAL with the supplied configuration.
    pub fn new(config: LinuxLoopbackBackendConfig) -> Self {
        Self { config }
    }

    /// Returns the Linux loopback backend configuration.
    pub fn config(&self) -> &LinuxLoopbackBackendConfig {
        &self.config
    }
}

impl LoopbackHal for PulseAudioLoopbackHal {
    fn backend_kind(&self) -> LoopbackBackendKind {
        LoopbackBackendKind::PulseAudioMonitor
    }

    fn enumerate_sources(&self) -> Result<Vec<LoopbackSourceInfo>, EmumbleError> {
        devices::enumerate_pa_monitor_sources()
    }

    fn start_session(
        &self,
        config: &LoopbackAudioConfig,
        raw_tx: mpsc::Sender<RawLoopbackChunk>,
        event_tx: mpsc::Sender<LoopbackSessionEvent>,
    ) -> Result<Box<dyn ActiveLoopbackSession>, EmumbleError> {
        config.validate()?;
        let (cmd_tx, cmd_rx) = std_mpsc::channel::<PaCmd>();
        let cfg = config.clone();
        let follow_default = self.config.follow_default_sink && cfg.device_id.is_none();
        let cmd_tx_cb = cmd_tx.clone();

        let ((device_id, sample_rate_hz, channels), join) = spawn_with_ready(
            "emumble-pa-loopback",
            "pulseaudio loopback",
            move |ready_tx| {
                run_pa_loop(
                    &cfg,
                    follow_default,
                    cmd_tx_cb,
                    cmd_rx,
                    ready_tx,
                    raw_tx,
                    event_tx,
                );
            },
        )?;

        Ok(Box::new(PaSessionHandle {
            device_id,
            sample_rate_hz,
            channels,
            cmd_tx: Some(cmd_tx),
            join: Some(join),
        }))
    }
}

struct PaStreamParams<'a> {
    target: &'a str,
    rate_hz: u32,
    channels: u16,
    frame_duration_ms: u32,
    raw_tx: &'a mpsc::Sender<RawLoopbackChunk>,
    cmd_tx: &'a std_mpsc::Sender<PaCmd>,
}

fn run_pa_loop(
    config: &LoopbackAudioConfig,
    follow_default: bool,
    cmd_tx: std_mpsc::Sender<PaCmd>,
    cmd_rx: std_mpsc::Receiver<PaCmd>,
    ready_tx: std_mpsc::SyncSender<Result<(String, u32, u16), String>>,
    raw_tx: mpsc::Sender<RawLoopbackChunk>,
    event_tx: mpsc::Sender<LoopbackSessionEvent>,
) {
    let Some(mut mainloop) = Mainloop::new() else {
        let _ = ready_tx.send(Err("failed to allocate pulseaudio mainloop".to_owned()));
        return;
    };
    let sig = MainloopSignalPtr::from_mainloop(&mainloop);
    let Some(ctx) = Context::new(&mainloop, "emumble-loopback") else {
        let _ = ready_tx.send(Err("failed to allocate pulseaudio context".to_owned()));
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
        let _ = ready_tx.send(Err(format!("pulseaudio connect failed: {err}")));
        return;
    }

    mainloop.lock();
    if let Err(err) = mainloop.start() {
        mainloop.unlock();
        let _ = ready_tx.send(Err(format!("pulseaudio mainloop start failed: {err}")));
        return;
    }

    if !wait_context_ready(&mut mainloop, &context) {
        context.borrow_mut().set_state_callback(None);
        mainloop.unlock();
        mainloop.stop();
        let _ = ready_tx.send(Err("pulseaudio context failed to become ready".to_owned()));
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
        &PaStreamParams {
            target,
            rate_hz: cur_rate,
            channels: cur_ch,
            frame_duration_ms: config.frame_duration_ms,
            raw_tx: &raw_tx,
            cmd_tx: &cmd_tx,
        },
    ) {
        Ok(s) => Some(s),
        Err(err) => {
            context.borrow_mut().disconnect();
            mainloop.unlock();
            mainloop.stop();
            let _ = ready_tx.send(Err(err.to_string()));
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
                        &PaStreamParams {
                            target,
                            rate_hz: new_rate,
                            channels: new_ch,
                            frame_duration_ms: config.frame_duration_ms,
                            raw_tx: &raw_tx,
                            cmd_tx: &cmd_tx,
                        },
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

fn setup_subscription(
    mainloop: &mut Mainloop,
    sig: MainloopSignalPtr,
    context: &Rc<RefCell<Context>>,
    cmd_tx: &std_mpsc::Sender<PaCmd>,
) {
    let tx = cmd_tx.clone();
    context
        .borrow_mut()
        .set_subscribe_callback(Some(Box::new(move |facility, op, _idx| {
            let relevant = matches!(
                (facility, op),
                (Some(Facility::Server), Some(SubOperation::Changed))
                    | (
                        Some(Facility::Source),
                        Some(SubOperation::Changed | SubOperation::New)
                    )
            );
            if relevant {
                let _ = tx.send(PaCmd::CheckRoute);
            }
        })));

    let op = context.borrow_mut().subscribe(
        InterestMaskSet::SERVER | InterestMaskSet::SOURCE,
        move |_| sig.signal(),
    );
    while op.get_state() == OpState::Running {
        mainloop.wait();
    }
}

fn resolve_source_format(
    mainloop: &mut Mainloop,
    sig: MainloopSignalPtr,
    context: &Rc<RefCell<Context>>,
    target: &str,
) -> (String, u32, u16) {
    let resolved = Rc::new(RefCell::new(None));
    let done = Rc::new(RefCell::new(false));
    let target_owned = target.to_owned();
    let op = {
        let res_ref = Rc::clone(&resolved);
        let done_ref = Rc::clone(&done);
        context
            .borrow()
            .introspect()
            .get_source_info_by_name(target, move |res| match res {
                ListResult::Item(info) => {
                    let id = info
                        .name
                        .as_ref()
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| target_owned.clone());
                    let rate = info.sample_spec.rate.max(8_000);
                    let ch = u16::from(info.sample_spec.channels).clamp(1, 8);
                    *res_ref.borrow_mut() = Some((id, rate, ch));
                }
                ListResult::End | ListResult::Error => {
                    *done_ref.borrow_mut() = true;
                    sig.signal();
                }
            })
    };
    while !*done.borrow() && op.get_state() == OpState::Running {
        mainloop.wait();
    }
    resolved.borrow_mut().take().unwrap_or_else(|| {
        (
            target.to_owned(),
            LOOPBACK_SAMPLE_RATE_HZ,
            LOOPBACK_CHANNELS,
        )
    })
}

fn open_record_stream(
    mainloop: &mut Mainloop,
    sig: MainloopSignalPtr,
    context: &Rc<RefCell<Context>>,
    params: &PaStreamParams<'_>,
) -> Result<Rc<RefCell<Stream>>, MediaError> {
    let spec = Spec {
        format: Format::F32le,
        channels: params.channels as u8,
        rate: params.rate_hz,
    };
    if !spec.is_valid() {
        return Err(MediaError::InvalidParameter(format!(
            "invalid pulseaudio sample spec: {} Hz, {} ch",
            params.rate_hz, params.channels
        )));
    }
    let stream = Rc::new(RefCell::new(
        Stream::new(&mut context.borrow_mut(), "emumble-loopback", &spec, None).ok_or_else(
            || MediaError::BackendUnavailable("failed to create pulseaudio stream".to_owned()),
        )?,
    ));

    stream
        .borrow_mut()
        .set_state_callback(Some(Box::new(move || sig.signal())));

    let frag_bytes = ((u64::from(params.rate_hz) * u64::from(params.frame_duration_ms)) / 1000)
        .max(1) as u32
        * u32::from(params.channels)
        * 4;
    let attr = BufferAttr {
        maxlength: u32::MAX,
        tlength: u32::MAX,
        prebuf: u32::MAX,
        minreq: u32::MAX,
        fragsize: frag_bytes,
    };

    stream
        .borrow_mut()
        .connect_record(
            Some(params.target),
            Some(&attr),
            StreamFlagSet::ADJUST_LATENCY,
        )
        .map_err(|err| {
            MediaError::BackendUnavailable(format!("pulseaudio connect_record failed: {err}"))
        })?;

    loop {
        match stream.borrow().get_state() {
            StreamState::Ready => break,
            StreamState::Failed | StreamState::Terminated => {
                stream.borrow_mut().set_state_callback(None);
                return Err(MediaError::BackendUnavailable(
                    "pulseaudio stream failed to enter ready state".to_owned(),
                ));
            }
            _ => mainloop.wait(),
        }
    }

    attach_stream_callbacks(
        &stream,
        params.rate_hz,
        params.channels,
        params.raw_tx,
        params.cmd_tx,
    );
    Ok(stream)
}

fn attach_stream_callbacks(
    stream: &Rc<RefCell<Stream>>,
    rate_hz: u32,
    channels: u16,
    raw_tx: &mpsc::Sender<RawLoopbackChunk>,
    cmd_tx: &std_mpsc::Sender<PaCmd>,
) {
    let cmd = cmd_tx.clone();
    let stream_weak = Rc::downgrade(stream);
    stream
        .borrow_mut()
        .set_state_callback(Some(Box::new(move || {
            if let Some(s) = stream_weak.upgrade()
                && matches!(
                    s.borrow().get_state(),
                    StreamState::Failed | StreamState::Terminated
                )
            {
                let _ = cmd.send(PaCmd::StreamFailed);
            }
        })));

    let stream_weak = Rc::downgrade(stream);
    let tx = raw_tx.clone();
    stream
        .borrow_mut()
        .set_read_callback(Some(Box::new(move |_nbytes| {
            let Some(s) = stream_weak.upgrade() else {
                return;
            };
            let mut s_ref = s.borrow_mut();
            loop {
                match s_ref.peek() {
                    Ok(PeekResult::Empty) | Err(_) => break,
                    Ok(PeekResult::Hole(hole_bytes)) => {
                        let hole_samples = hole_bytes / 4;
                        if hole_samples > 0 {
                            let _ = tx.try_send(RawLoopbackChunk {
                                samples_interleaved: vec![0.0; hole_samples],
                                sample_rate_hz: rate_hz,
                                channels,
                                is_silent: true,
                            });
                        }
                        let _ = s_ref.discard();
                    }
                    Ok(PeekResult::Data(bytes)) => {
                        let samples = decode_f32le_bytes(bytes);
                        if !samples.is_empty() {
                            let _ = tx.try_send(RawLoopbackChunk {
                                samples_interleaved: samples,
                                sample_rate_hz: rate_hz,
                                channels,
                                is_silent: false,
                            });
                        }
                        let _ = s_ref.discard();
                    }
                }
            }
        })));
}
