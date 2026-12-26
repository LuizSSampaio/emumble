//! PulseAudio `.monitor` stream opening, introspection, and subscription setup.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc as std_mpsc;

use libpulse_binding as pulse;
use pulse::callbacks::ListResult;
use pulse::context::Context;
use pulse::context::subscribe::{Facility, InterestMaskSet, Operation as SubOperation};
use pulse::def::BufferAttr;
use pulse::mainloop::threaded::Mainloop;
use pulse::operation::State as OpState;
use pulse::sample::{Format, Spec};
use pulse::stream::{FlagSet as StreamFlagSet, PeekResult, State as StreamState, Stream};
use tokio::sync::mpsc;

use super::devices::MainloopSignalPtr;
use crate::hal::RawLoopbackChunk;
use crate::traits::{LOOPBACK_CHANNELS, LOOPBACK_SAMPLE_RATE_HZ, MediaError};

pub(super) enum PaCmd {
    CheckRoute,
    StreamFailed,
    Stop,
}

pub(super) fn setup_subscription(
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

pub(super) fn resolve_source_format(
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

#[allow(clippy::too_many_arguments)]
pub(super) fn open_record_stream(
    mainloop: &mut Mainloop,
    sig: MainloopSignalPtr,
    context: &Rc<RefCell<Context>>,
    target: &str,
    rate_hz: u32,
    channels: u16,
    frame_duration_ms: u32,
    raw_tx: &mpsc::Sender<RawLoopbackChunk>,
    cmd_tx: &std_mpsc::Sender<PaCmd>,
) -> Result<Rc<RefCell<Stream>>, MediaError> {
    let spec = Spec {
        format: Format::F32le,
        channels: channels as u8,
        rate: rate_hz,
    };
    if !spec.is_valid() {
        return Err(MediaError::InvalidParameter(format!(
            "invalid pulseaudio sample spec: {rate_hz} Hz, {channels} ch"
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

    let frag_bytes = ((u64::from(rate_hz) * u64::from(frame_duration_ms)) / 1000).max(1) as u32
        * u32::from(channels)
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
        .connect_record(Some(target), Some(&attr), StreamFlagSet::ADJUST_LATENCY)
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

    attach_stream_callbacks(&stream, rate_hz, channels, raw_tx, cmd_tx);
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
                        let samples: Vec<f32> = bytes
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .map(|b| f32::from_le_bytes(*b))
                            .collect();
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
