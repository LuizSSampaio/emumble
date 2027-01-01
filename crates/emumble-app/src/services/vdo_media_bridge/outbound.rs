//! Outbound capture encoder pump and unexpected capture-end watcher tasks.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use emumble_core::events::{AppEvent, NoticeLevel, UiWaker, VdoPublishStartDto};
use emumble_media::{
    CaptureSessionEvent, CapturedVideoFrame, LiveMediaPipeline, PixelFormat, ScreenCaptureConfig,
    VideoCodecKind,
};
use emumble_vdo::LiveVdoCoordinator;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tracing::warn;

use super::codec::{EncodeFrameArgs, encode_and_push_frame, map_encoder_backend, preset_fps};

const ENCODE_WARN_COOLDOWN: Duration = Duration::from_secs(5);

pub(super) type CaptureEndedCb = Arc<dyn Fn(u64, String) + Send + Sync>;

pub(super) struct OutboundState {
    pub(super) cancel_tx: watch::Sender<bool>,
    pub(super) task: JoinHandle<()>,
    pub(super) event_task: JoinHandle<()>,
}

pub(super) struct OutboundSpawnArgs {
    pub(super) gen_id: u64,
    pub(super) lifecycle_gen: u64,
    pub(super) outbound_gen: Arc<AtomicU64>,
    pub(super) live_media: Arc<LiveMediaPipeline>,
    pub(super) live_vdo: Arc<LiveVdoCoordinator>,
    pub(super) event_tx: mpsc::UnboundedSender<AppEvent>,
    pub(super) waker: Arc<dyn UiWaker>,
    pub(super) dto: VdoPublishStartDto,
    pub(super) custom_bitrate_kbps: Option<u32>,
    pub(super) codec: VideoCodecKind,
    pub(super) frame_rx: mpsc::Receiver<CapturedVideoFrame>,
    pub(super) cap_event_rx: mpsc::Receiver<CaptureSessionEvent>,
    pub(super) ended_cb: Option<CaptureEndedCb>,
}

pub(super) fn build_capture_config(dto: &VdoPublishStartDto) -> ScreenCaptureConfig {
    ScreenCaptureConfig {
        source_id: dto.source_id.clone(),
        target_fps: preset_fps(&dto.preset),
        include_cursor: true,
        preferred_format: PixelFormat::Bgra8,
        persist_token: None,
    }
}

pub(super) fn spawn_outbound_tasks(args: OutboundSpawnArgs) -> OutboundState {
    let OutboundSpawnArgs {
        gen_id,
        lifecycle_gen,
        outbound_gen,
        live_media,
        live_vdo,
        event_tx,
        waker,
        dto,
        custom_bitrate_kbps,
        codec,
        mut frame_rx,
        mut cap_event_rx,
        ended_cb,
    } = args;
    let (cancel_tx, mut cancel_rx) = watch::channel(false);
    let mut event_cancel_rx = cancel_rx.clone();
    let preset = dto.preset;
    let backend = map_encoder_backend(dto.encoder);
    let configured = Arc::new(AtomicBool::new(false));

    let task_outbound_gen = Arc::clone(&outbound_gen);
    let task = tokio::spawn(async move {
        let mut last_warn: Option<(Instant, String)> = None;
        while !*cancel_rx.borrow() {
            let maybe_frame = tokio::select! {
                biased;
                _ = cancel_rx.changed() => break,
                f = frame_rx.recv() => f,
            };
            let Some(frame) = maybe_frame else { break };
            let m = Arc::clone(&live_media);
            let v = Arc::clone(&live_vdo);
            let og = Arc::clone(&task_outbound_gen);
            let preset_c = preset.clone();
            let cfg_flag = Arc::clone(&configured);
            let res = tokio::task::spawn_blocking(move || {
                encode_and_push_frame(EncodeFrameArgs {
                    gen_id,
                    outbound_gen: &og,
                    media: &m,
                    vdo: &v,
                    frame: &frame,
                    configured: &cfg_flag,
                    codec,
                    backend,
                    preset: &preset_c,
                    custom_bitrate_kbps,
                })
            })
            .await;
            if let Ok(Err(err)) = res {
                let msg = err.to_string();
                let now = Instant::now();
                let should_emit = last_warn.as_ref().is_none_or(|(at, prev)| {
                    prev != &msg || now.duration_since(*at) >= ENCODE_WARN_COOLDOWN
                });
                if should_emit {
                    last_warn = Some((now, msg.clone()));
                    warn!(error = %msg, "outbound video encoding failed");
                    let _ = event_tx.send(AppEvent::Notification {
                        level: NoticeLevel::Warning,
                        message: format!("Screen share video encoding warning: {msg}"),
                    });
                    waker.wake();
                }
            }
        }
    });

    let event_task = tokio::spawn(async move {
        loop {
            tokio::select! {
                biased;
                _ = event_cancel_rx.changed() => break,
                evt = cap_event_rx.recv() => match evt {
                    Some(CaptureSessionEvent::Closed { reason })
                    | Some(CaptureSessionEvent::Error { reason }) => {
                        if outbound_gen.load(Ordering::Acquire) == gen_id
                            && !*event_cancel_rx.borrow()
                            && let Some(ref cb) = ended_cb
                        {
                            cb(lifecycle_gen, reason);
                        }
                        break;
                    }
                    None => break,
                    _ => {}
                }
            }
        }
    });

    OutboundState {
        cancel_tx,
        task,
        event_task,
    }
}
