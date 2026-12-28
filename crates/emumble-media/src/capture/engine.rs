//! Background capture worker, pacer loop, and transient session recovery.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tokio::sync::{Notify, mpsc};
use tracing::warn;

use super::fanout::{CaptureShared, broadcast_event, handle_event, publish_frame, set_error};
use super::pacer::CapturePacer;
use crate::hal::{ActiveCaptureSession, CaptureSessionEvent, ScreenCaptureHal};
use crate::platform::ScreenCaptureBackendKind;
use crate::traits::{CapturedVideoFrame, ScreenCaptureConfig};

const EVENT_CHANNEL_CAPACITY: usize = 32;
const HAL_FRAME_BUFFER: usize = 16;
const MAX_RECOVERY_ATTEMPTS: usize = 5;

pub(super) struct ActiveWorker {
    stop_flag: Arc<AtomicBool>,
    stop_notify: Arc<Notify>,
    handle: Option<JoinHandle<()>>,
}

impl ActiveWorker {
    pub(super) fn stop(mut self) {
        self.signal_and_join();
    }

    fn signal_and_join(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        self.stop_notify.notify_one();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for ActiveWorker {
    fn drop(&mut self) {
        self.signal_and_join();
    }
}

pub(super) struct WorkerStartArgs {
    pub(super) hal: Arc<dyn ScreenCaptureHal>,
    pub(super) config: ScreenCaptureConfig,
    pub(super) session: Box<dyn ActiveCaptureSession>,
    pub(super) frame_rx: mpsc::Receiver<CapturedVideoFrame>,
    pub(super) event_rx: mpsc::Receiver<CaptureSessionEvent>,
    pub(super) pacer: CapturePacer,
    pub(super) shared: Arc<CaptureShared>,
    pub(super) stop_flag: Arc<AtomicBool>,
    pub(super) stop_notify: Arc<Notify>,
}

pub(super) fn spawn_capture_worker(args: WorkerStartArgs) -> std::io::Result<ActiveWorker> {
    let stop_flag = Arc::clone(&args.stop_flag);
    let stop_notify = Arc::clone(&args.stop_notify);
    let handle = std::thread::Builder::new()
        .name("emumble-capture-pacer".to_owned())
        .spawn(move || run_worker_loop(args))?;
    Ok(ActiveWorker {
        stop_flag,
        stop_notify,
        handle: Some(handle),
    })
}

fn run_worker_loop(mut args: WorkerStartArgs) {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
    else {
        set_error(&args.shared, "failed to create capture pacer tokio runtime");
        return;
    };

    rt.block_on(async move {
        let mut session: Option<Box<dyn ActiveCaptureSession>> = Some(args.session);
        let frame_interval = args.pacer.frame_interval();
        let mut ticker = tokio::time::interval(frame_interval);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut last_publish = Instant::now();
        let mut recovery_attempts = 0usize;
        let mut event_closed = false;

        while !args.stop_flag.load(Ordering::Acquire) {
            tokio::select! {
                biased;
                _ = args.stop_notify.notified() => break,
                maybe_event = args.event_rx.recv(), if !event_closed => {
                    match maybe_event {
                        Some(event) => {
                            let stop_now = handle_event(&args.shared, &mut args.pacer, &event, &mut last_publish);
                            broadcast_event(&args.shared, event);
                            if stop_now {
                                session.take();
                                break;
                            }
                        }
                        None => event_closed = true,
                    }
                }
                maybe_frame = args.frame_rx.recv() => {
                    match maybe_frame {
                        Some(frame) => match args.pacer.accept_frame(frame) {
                            Ok(paced) => {
                                recovery_attempts = 0;
                                args.shared.status.lock().expect("capture status lock").recovering = false;
                                publish_frame(&args.shared, &args.pacer, paced);
                                last_publish = Instant::now();
                            }
                            Err(err) => warn!(error = %err, "dropping invalid captured video frame"),
                        },
                        None => {
                            session.take();
                            if args.stop_flag.load(Ordering::Acquire) {
                                break;
                            }
                            if args.hal.backend_kind()
                                == ScreenCaptureBackendKind::WaylandPortalPipeWire
                            {
                                set_error(
                                    &args.shared,
                                    "wayland portal capture ended; start sharing again",
                                );
                                break;
                            }
                            if recovery_attempts >= MAX_RECOVERY_ATTEMPTS {
                                set_error(&args.shared, "capture session terminated after recovery retries");
                                break;
                            }
                            recovery_attempts += 1;
                            let backoff = Duration::from_millis(25 * recovery_attempts as u64);
                            tokio::select! {
                                _ = args.stop_notify.notified() => break,
                                _ = tokio::time::sleep(backoff) => {}
                            }
                            if args.stop_flag.load(Ordering::Acquire) {
                                break;
                            }
                            let (ntx, nrx) = mpsc::channel(HAL_FRAME_BUFFER);
                            let (etx, erx) = mpsc::channel(EVENT_CHANNEL_CAPACITY);
                            match args.hal.start_session(&args.config, ntx, etx) {
                                Ok(new_sess) => {
                                    let token = new_sess.restore_token();
                                    session = Some(new_sess);
                                    args.frame_rx = nrx;
                                    args.event_rx = erx;
                                    event_closed = false;
                                    let mut st = args.shared.status.lock().expect("capture status lock");
                                    st.recovering = false;
                                    if token.is_some() {
                                        st.restore_token = token;
                                    }
                                }
                                Err(err) => set_error(&args.shared, format!("capture recovery failed: {err}")),
                            }
                        }
                    }
                }
                _ = ticker.tick() => {
                    if last_publish.elapsed() >= frame_interval
                        && let Some(repaced) = args.pacer.repace_last_frame()
                    {
                        publish_frame(&args.shared, &args.pacer, repaced);
                        last_publish = Instant::now();
                    }
                }
            }
        }

        drop(session);
        let mut st = args.shared.status.lock().expect("capture status lock");
        st.capturing = false;
        st.recovering = false;
    });
}
