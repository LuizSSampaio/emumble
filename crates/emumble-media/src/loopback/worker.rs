//! Loopback worker thread spawner and `tokio::select!` event/resampling/silence loop.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use tokio::sync::Notify;
use tracing::warn;

use super::engine::{LoopbackWorkerArgs, WorkerCtx};
use super::state::WorkerHandle;
use crate::hal::LoopbackSessionEvent;
use crate::traits::LOOPBACK_CHANNELS;

const MAX_SILENCE_CATCHUP_FRAMES: usize = 3;
const REBIND_BACKOFF_MS: u64 = 100;

pub(crate) fn spawn_worker(args: LoopbackWorkerArgs) -> Result<WorkerHandle, std::io::Error> {
    let stop_flag = Arc::new(AtomicBool::new(false));
    let stop_notify = Arc::new(Notify::new());
    let config_notify = Arc::new(Notify::new());

    let worker_stop = Arc::clone(&stop_flag);
    let worker_stop_notify = Arc::clone(&stop_notify);
    let worker_config_notify = Arc::clone(&config_notify);

    let join = thread::Builder::new()
        .name("emumble-loopback-worker".to_owned())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
            {
                Ok(rt) => rt,
                Err(err) => {
                    warn!("failed to build loopback worker runtime: {err}");
                    return;
                }
            };
            rt.block_on(run_worker(
                args,
                worker_stop,
                worker_stop_notify,
                worker_config_notify,
            ));
        })?;

    Ok(WorkerHandle {
        stop_flag,
        stop_notify,
        config_notify,
        join: Some(join),
    })
}

async fn run_worker(
    args: LoopbackWorkerArgs,
    stop_flag: Arc<AtomicBool>,
    stop_notify: Arc<Notify>,
    config_notify: Arc<Notify>,
) {
    let out_samples = args.resampler.out_frames_per_packet() * usize::from(LOOPBACK_CHANNELS);
    let follow_default = args.initial_config.device_id.is_none();
    let mut ctx = WorkerCtx {
        hal: args.hal,
        shared: args.shared,
        session: Some(args.initial_session),
        config: args.initial_config,
        raw_rx: args.raw_rx,
        event_rx: args.event_rx,
        ring_producer: args.ring_producer,
        resampler: args.resampler,
        next_pts_us: 0,
        silence_buf: vec![0.0; out_samples],
        gain_scratch: vec![0.0; out_samples],
        follow_default,
    };

    let mut next_deadline = tokio::time::Instant::now() + ctx.frame_duration();
    let mut rebind_pending = false;
    let mut next_rebind_at: Option<tokio::time::Instant> = None;
    let mut event_closed = false;
    let mut raw_closed = false;

    while !stop_flag.load(Ordering::Acquire) {
        tokio::select! {
            biased;
            _ = stop_notify.notified() => break,
            _ = config_notify.notified() => ctx.refresh_config(),
            maybe_event = ctx.event_rx.recv(), if !event_closed => match maybe_event {
                Some(event) => {
                    let invalidated = matches!(event, LoopbackSessionEvent::DeviceInvalidated { .. });
                    ctx.handle_event(event);
                    if invalidated {
                        if ctx.rebind_session() {
                            event_closed = false;
                            raw_closed = false;
                            rebind_pending = false;
                            next_rebind_at = None;
                        } else {
                            rebind_pending = true;
                            next_rebind_at.get_or_insert_with(|| {
                                tokio::time::Instant::now() + Duration::from_millis(REBIND_BACKOFF_MS)
                            });
                        }
                    }
                }
                None => {
                    event_closed = true;
                    ctx.session = None;
                    rebind_pending = true;
                    next_rebind_at.get_or_insert_with(|| {
                        tokio::time::Instant::now() + Duration::from_millis(REBIND_BACKOFF_MS)
                    });
                }
            },
            maybe_chunk = ctx.raw_rx.recv(), if !raw_closed => match maybe_chunk {
                Some(chunk) => {
                    if ctx.handle_chunk(chunk) {
                        next_deadline = tokio::time::Instant::now() + ctx.frame_duration();
                    }
                }
                None => {
                    raw_closed = true;
                    ctx.session = None;
                    rebind_pending = true;
                    next_rebind_at.get_or_insert_with(|| {
                        tokio::time::Instant::now() + Duration::from_millis(REBIND_BACKOFF_MS)
                    });
                }
            },
            _ = tokio::time::sleep_until(next_deadline) => {
                let step = ctx.frame_duration();
                let now = tokio::time::Instant::now();
                if ctx.config.silence_padding {
                    let mut emitted = 0;
                    while next_deadline <= now && emitted < MAX_SILENCE_CATCHUP_FRAMES {
                        ctx.emit_silence_frame();
                        next_deadline += step;
                        emitted += 1;
                    }
                }
                if next_deadline <= now {
                    next_deadline = now + step;
                }
                if rebind_pending
                    && ctx.session.is_none()
                    && next_rebind_at.is_some_and(|at| now >= at)
                {
                    if ctx.rebind_session() {
                        event_closed = false;
                        raw_closed = false;
                        rebind_pending = false;
                        next_rebind_at = None;
                    } else {
                        next_rebind_at =
                            Some(tokio::time::Instant::now() + Duration::from_millis(REBIND_BACKOFF_MS));
                    }
                }
            }
        }
    }
    ctx.session = None;
}
