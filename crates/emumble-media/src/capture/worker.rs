//! Background capture worker loop, frame pacing, and transient session recovery.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use emumble_core::lock_unpoisoned;
use tokio::sync::{Notify, mpsc};
use tracing::warn;

use super::{CaptureShared, EVENT_CHANNEL_CAPACITY, HAL_FRAME_CAPACITY};
use crate::hal::{ActiveCaptureSession, CaptureSessionEvent, ScreenCaptureHal};
use crate::platform::ScreenCaptureBackendKind;
use crate::platform::session::TokioWorkerThread;
use crate::traits::{CapturedVideoFrame, MAX_FPS, MediaError, ScreenCaptureConfig};

const MAX_RECOVERY_ATTEMPTS: usize = 5;

/// Monotonic frame pacer and last-frame cache for screen/window capture streams.
#[derive(Debug, Clone)]
pub struct CapturePacer {
    start: Instant,
    target_fps: u32,
    last_pts_us: Option<u64>,
    last_frame: Option<CapturedVideoFrame>,
    published_frames: u64,
    repaced_frames: u64,
}

impl CapturePacer {
    /// Creates a new capture pacer targeting `target_fps` (`1..=240`).
    pub fn new(target_fps: u32) -> Result<Self, MediaError> {
        validate_fps(target_fps)?;
        Ok(Self {
            start: Instant::now(),
            target_fps,
            last_pts_us: None,
            last_frame: None,
            published_frames: 0,
            repaced_frames: 0,
        })
    }

    /// Returns the configured target FPS.
    pub const fn target_fps(&self) -> u32 {
        self.target_fps
    }

    /// Updates the target FPS (`1..=240`).
    pub fn set_target_fps(&mut self, target_fps: u32) -> Result<(), MediaError> {
        validate_fps(target_fps)?;
        self.target_fps = target_fps;
        Ok(())
    }

    /// Returns the pacing interval corresponding to `target_fps`.
    pub fn frame_interval(&self) -> Duration {
        Duration::from_nanos(1_000_000_000 / u64::from(self.target_fps))
    }

    /// Computes the next strictly monotonic presentation timestamp in microseconds.
    pub fn next_pts_us(&mut self) -> u64 {
        let elapsed_us = u64::try_from(self.start.elapsed().as_micros()).unwrap_or(u64::MAX);
        let pts = match self.last_pts_us {
            Some(prev) if elapsed_us <= prev => prev.saturating_add(1),
            _ => elapsed_us,
        };
        self.last_pts_us = Some(pts);
        pts
    }

    /// Validates `frame`, stamps a monotonic `pts_us`, caches it, and returns it for publication.
    pub fn accept_frame(
        &mut self,
        mut frame: CapturedVideoFrame,
    ) -> Result<CapturedVideoFrame, MediaError> {
        frame.validate()?;
        frame.meta.pts_us = self.next_pts_us();
        self.last_frame = Some(frame.clone());
        self.published_frames = self.published_frames.saturating_add(1);
        Ok(frame)
    }

    /// Re-emits the most recently accepted frame with a fresh monotonic `pts_us`.
    ///
    /// Used when the desktop is static (`WAIT_TIMEOUT`) or during transient `AccessLost` recovery.
    pub fn repace_last_frame(&mut self) -> Option<CapturedVideoFrame> {
        let mut frame = self.last_frame.clone()?;
        frame.meta.pts_us = self.next_pts_us();
        self.repaced_frames = self.repaced_frames.saturating_add(1);
        self.published_frames = self.published_frames.saturating_add(1);
        Some(frame)
    }

    /// Clears the cached last frame.
    pub fn clear_last_frame(&mut self) {
        self.last_frame = None;
    }

    /// Returns a reference to the most recently accepted frame, if any.
    pub fn last_frame(&self) -> Option<&CapturedVideoFrame> {
        self.last_frame.as_ref()
    }

    /// Returns total published frames (fresh + re-paced).
    pub const fn published_frames(&self) -> u64 {
        self.published_frames
    }

    /// Returns total re-paced frames emitted during static timeouts or recovery.
    pub const fn repaced_frames(&self) -> u64 {
        self.repaced_frames
    }
}

fn validate_fps(target_fps: u32) -> Result<(), MediaError> {
    if target_fps == 0 || target_fps > MAX_FPS {
        return Err(MediaError::InvalidParameter(format!(
            "target_fps {target_fps} must be within 1..={MAX_FPS}"
        )));
    }
    Ok(())
}

pub(super) struct WorkerStartArgs {
    pub(super) hal: Arc<dyn ScreenCaptureHal>,
    pub(super) config: ScreenCaptureConfig,
    pub(super) session: Box<dyn ActiveCaptureSession>,
    pub(super) frame_rx: mpsc::Receiver<CapturedVideoFrame>,
    pub(super) event_rx: mpsc::Receiver<CaptureSessionEvent>,
    pub(super) pacer: CapturePacer,
    pub(super) shared: Arc<CaptureShared>,
}

pub(super) fn spawn_capture_worker(args: WorkerStartArgs) -> std::io::Result<TokioWorkerThread> {
    TokioWorkerThread::spawn("emumble-capture-pacer", move |stop_flag, stop_notify, _| {
        run_worker_loop(args, stop_flag, stop_notify);
    })
}

fn run_worker_loop(
    mut args: WorkerStartArgs,
    stop_flag: Arc<AtomicBool>,
    stop_notify: Arc<Notify>,
) {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
    else {
        args.shared
            .set_error("failed to create capture pacer tokio runtime");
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

        while !stop_flag.load(Ordering::Acquire) {
            tokio::select! {
                biased;
                _ = stop_notify.notified() => break,
                maybe_event = args.event_rx.recv(), if !event_closed => {
                    match maybe_event {
                        Some(event) => {
                            let stop_now = args.shared.handle_event(&mut args.pacer, &event, &mut last_publish);
                            args.shared.broadcast_event(event);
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
                                lock_unpoisoned(&args.shared.status).recovering = false;
                                args.shared.publish_frame(&args.pacer, paced);
                                last_publish = Instant::now();
                            }
                            Err(err) => warn!(error = %err, "dropping invalid captured video frame"),
                        },
                        None => {
                            session.take();
                            if stop_flag.load(Ordering::Acquire) {
                                break;
                            }
                            if args.hal.backend_kind()
                                == ScreenCaptureBackendKind::WaylandPortalPipeWire
                            {
                                args.shared.set_error(
                                    "wayland portal capture ended; start sharing again",
                                );
                                break;
                            }
                            if recovery_attempts >= MAX_RECOVERY_ATTEMPTS {
                                args.shared.set_error("capture session terminated after recovery retries");
                                break;
                            }
                            recovery_attempts += 1;
                            let backoff = Duration::from_millis(25 * recovery_attempts as u64);
                            tokio::select! {
                                _ = stop_notify.notified() => break,
                                _ = tokio::time::sleep(backoff) => {}
                            }
                            if stop_flag.load(Ordering::Acquire) {
                                break;
                            }
                            let (ntx, nrx) = mpsc::channel(HAL_FRAME_CAPACITY);
                            let (etx, erx) = mpsc::channel(EVENT_CHANNEL_CAPACITY);
                            match args.hal.start_session(&args.config, ntx, etx) {
                                Ok(new_sess) => {
                                    let token = new_sess.restore_token();
                                    session = Some(new_sess);
                                    args.frame_rx = nrx;
                                    args.event_rx = erx;
                                    event_closed = false;
                                    let mut st = lock_unpoisoned(&args.shared.status);
                                    st.recovering = false;
                                    if token.is_some() {
                                        st.restore_token = token;
                                    }
                                }
                                Err(err) => args.shared.set_error(format!("capture recovery failed: {err}")),
                            }
                        }
                    }
                }
                _ = ticker.tick() => {
                    if last_publish.elapsed() >= frame_interval
                        && let Some(repaced) = args.pacer.repace_last_frame()
                    {
                        args.shared.publish_frame(&args.pacer, repaced);
                        last_publish = Instant::now();
                    }
                }
            }
        }

        drop(session);
        let mut st = lock_unpoisoned(&args.shared.status);
        st.capturing = false;
        st.recovering = false;
    });
}
