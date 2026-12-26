//! PulseAudio `.monitor` source enumeration via `libpulse-binding` standard mainloop.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::rc::Rc;

use emumble_core::error::EmumbleError;
use libpulse_binding as pulse;
use pulse::callbacks::ListResult;
use pulse::context::{Context, FlagSet as ContextFlagSet, State as ContextState};
use pulse::mainloop::api::{Mainloop as MainloopTrait, MainloopInnerType};
use pulse::mainloop::standard::{IterateResult, Mainloop as StandardMainloop};
use pulse::mainloop::threaded::Mainloop as ThreadedMainloop;
use pulse::operation::State as OpState;

use crate::traits::{LoopbackSourceInfo, MediaError};

#[cfg(target_os = "linux")]
unsafe extern "C" {
    fn pa_threaded_mainloop_signal(m: *mut c_void, wait_for_accept: i32);
}

/// Thread-safe handle to signal a PulseAudio threaded mainloop without aliasing `&mut Mainloop`.
#[cfg(target_os = "linux")]
#[derive(Clone, Copy)]
pub(super) struct MainloopSignalPtr(*mut c_void);

#[cfg(target_os = "linux")]
unsafe impl Send for MainloopSignalPtr {}
#[cfg(target_os = "linux")]
unsafe impl Sync for MainloopSignalPtr {}

#[cfg(target_os = "linux")]
impl MainloopSignalPtr {
    pub(super) fn from_mainloop(ml: &ThreadedMainloop) -> Self {
        Self(ml.inner().get_ptr().cast())
    }

    #[inline]
    pub(super) fn signal(self) {
        unsafe { pa_threaded_mainloop_signal(self.0, 0) };
    }
}

struct RawPaSource {
    id: String,
    name: String,
    monitor_of_sink_name: Option<String>,
    sample_rate_hz: u32,
    channels: u16,
}

/// Enumerates PulseAudio sources with `monitor_of_sink.is_some()` (`.monitor` sources).
pub(super) fn enumerate_pa_monitor_sources() -> Result<Vec<LoopbackSourceInfo>, EmumbleError> {
    let mut mainloop = StandardMainloop::new().ok_or_else(|| {
        MediaError::BackendUnavailable("failed to create pulseaudio mainloop".to_owned())
    })?;
    let context = Rc::new(RefCell::new(
        Context::new(&mainloop, "emumble-loopback-enum").ok_or_else(|| {
            MediaError::BackendUnavailable("failed to create pulseaudio context".to_owned())
        })?,
    ));

    let ready = Rc::new(Cell::new(false));
    let failed = Rc::new(Cell::new(false));
    {
        let ctx_ref = Rc::clone(&context);
        let ready_ref = Rc::clone(&ready);
        let failed_ref = Rc::clone(&failed);
        context
            .borrow_mut()
            .set_state_callback(Some(Box::new(move || match ctx_ref.borrow().get_state() {
                ContextState::Ready => ready_ref.set(true),
                ContextState::Failed | ContextState::Terminated => failed_ref.set(true),
                _ => {}
            })));
    }

    context
        .borrow_mut()
        .connect(None, ContextFlagSet::NOFLAGS, None)
        .map_err(|err| {
            MediaError::BackendUnavailable(format!("pulseaudio context connect failed: {err}"))
        })?;

    while !ready.get() {
        if failed.get() {
            context.borrow_mut().set_state_callback(None);
            return Err(MediaError::BackendUnavailable(
                "pulseaudio daemon unavailable during enumeration".to_owned(),
            )
            .into());
        }
        match mainloop.iterate(true) {
            IterateResult::Success(_) => {}
            IterateResult::Quit(_) | IterateResult::Err(_) => {
                context.borrow_mut().set_state_callback(None);
                return Err(MediaError::BackendUnavailable(
                    "pulseaudio mainloop failed during enumeration".to_owned(),
                )
                .into());
            }
        }
    }
    context.borrow_mut().set_state_callback(None);

    let default_sink = query_default_sink_name(&mut mainloop, &context);
    let raw_sources = query_monitor_sources(&mut mainloop, &context);
    context.borrow_mut().disconnect();

    let mut out: Vec<LoopbackSourceInfo> = raw_sources
        .into_iter()
        .map(|src| {
            let is_default = default_sink.as_deref().is_some_and(|def| {
                src.monitor_of_sink_name.as_deref() == Some(def)
                    || src.id == format!("{def}.monitor")
            });
            LoopbackSourceInfo {
                id: src.id,
                name: src.name,
                is_default,
                sample_rate_hz: src.sample_rate_hz.max(8_000),
                channels: src.channels.clamp(1, 8),
                is_monitor: true,
            }
        })
        .collect();

    if !out.is_empty() && !out.iter().any(|s| s.is_default) {
        out[0].is_default = true;
    }
    Ok(out)
}

fn query_default_sink_name(
    mainloop: &mut StandardMainloop,
    context: &Rc<RefCell<Context>>,
) -> Option<String> {
    let result = Rc::new(RefCell::new(None));
    let done = Rc::new(Cell::new(false));
    let op = {
        let res_ref = Rc::clone(&result);
        let done_ref = Rc::clone(&done);
        context.borrow().introspect().get_server_info(move |info| {
            if let Some(sink) = &info.default_sink_name {
                *res_ref.borrow_mut() = Some(sink.to_string());
            }
            done_ref.set(true);
        })
    };
    while !done.get() && op.get_state() == OpState::Running {
        if !matches!(mainloop.iterate(true), IterateResult::Success(_)) {
            break;
        }
    }
    result.borrow_mut().take()
}

fn query_monitor_sources(
    mainloop: &mut StandardMainloop,
    context: &Rc<RefCell<Context>>,
) -> Vec<RawPaSource> {
    let list = Rc::new(RefCell::new(Vec::new()));
    let done = Rc::new(Cell::new(false));
    let op = {
        let list_ref = Rc::clone(&list);
        let done_ref = Rc::clone(&done);
        context
            .borrow()
            .introspect()
            .get_source_info_list(move |res| match res {
                ListResult::Item(info) => {
                    if info.monitor_of_sink.is_some()
                        && let Some(id) = info.name.as_ref().map(|s| s.to_string())
                    {
                        let name = info
                            .description
                            .as_ref()
                            .map(|s| s.to_string())
                            .unwrap_or_else(|| id.clone());
                        let monitor_of_sink_name =
                            info.monitor_of_sink_name.as_ref().map(|s| s.to_string());
                        list_ref.borrow_mut().push(RawPaSource {
                            id,
                            name,
                            monitor_of_sink_name,
                            sample_rate_hz: info.sample_spec.rate,
                            channels: u16::from(info.sample_spec.channels),
                        });
                    }
                }
                ListResult::End | ListResult::Error => done_ref.set(true),
            })
    };
    while !done.get() && op.get_state() == OpState::Running {
        if !matches!(mainloop.iterate(true), IterateResult::Success(_)) {
            break;
        }
    }
    list.borrow_mut().drain(..).collect()
}
