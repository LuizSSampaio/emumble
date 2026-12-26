//! Cross-domain video capture/encode/decode bridge between `LiveMediaPipeline` and `LiveVdoCoordinator`.

mod codec;
mod frame_store;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use emumble_core::EmumbleError;
use emumble_core::events::{AppEvent, NoticeLevel, UiWaker, VdoPublishStartDto, VdoVideoCodecDto};
use emumble_media::{
    LiveMediaPipeline, MediaPipeline, PixelFormat, ScreenCaptureConfig, ScreenCaptureProvider,
    VideoCodecKind,
};
use emumble_vdo::{
    LiveVdoCoordinator, VdoInboundVideoPacket, VdoInboundVideoSink, VdoKeyframeRequestSink,
};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tracing::{debug, warn};

pub use codec::{build_encoder_config, media_to_vdo_codec};
pub use frame_store::VdoDecodedFrameStore;

use self::codec::{
    DecoderSlot, EncodeFrameArgs, decode_inbound_packet, dto_to_codec_kind, encode_and_push_frame,
    map_encoder_backend, preset_fps,
};

struct OutboundState {
    cancel_tx: watch::Sender<bool>,
    task: JoinHandle<()>,
}

/// Bridges outbound screen capture encoding and inbound video decoding for VDO.ninja streams.
pub struct VdoMediaBridge {
    live_media: Arc<LiveMediaPipeline>,
    live_vdo: Arc<LiveVdoCoordinator>,
    frame_store: Arc<VdoDecodedFrameStore>,
    event_tx: mpsc::UnboundedSender<AppEvent>,
    waker: Arc<dyn UiWaker>,
    outbound_gen: AtomicU64,
    outbound: Mutex<Option<OutboundState>>,
    decoders: Mutex<HashMap<String, DecoderSlot>>,
}

impl VdoMediaBridge {
    pub fn new(
        live_media: Arc<LiveMediaPipeline>,
        live_vdo: Arc<LiveVdoCoordinator>,
        frame_store: Arc<VdoDecodedFrameStore>,
        event_tx: mpsc::UnboundedSender<AppEvent>,
        waker: Arc<dyn UiWaker>,
    ) -> Self {
        Self {
            live_media,
            live_vdo,
            frame_store,
            event_tx,
            waker,
            outbound_gen: AtomicU64::new(0),
            outbound: Mutex::new(None),
            decoders: Mutex::new(HashMap::new()),
        }
    }

    pub fn frame_store(&self) -> &Arc<VdoDecodedFrameStore> {
        &self.frame_store
    }

    /// Selects the target video codec (explicit or probed `H264` -> `Vp8` fallback).
    pub fn resolve_codec(&self, requested: Option<VdoVideoCodecDto>) -> VideoCodecKind {
        if let Some(dto) = requested {
            return dto_to_codec_kind(dto);
        }
        let caps = self.live_media.encoder_capabilities();
        if caps
            .iter()
            .any(|c| c.available && c.codec == VideoCodecKind::H264)
        {
            VideoCodecKind::H264
        } else if caps
            .iter()
            .any(|c| c.available && c.codec == VideoCodecKind::Vp8)
        {
            VideoCodecKind::Vp8
        } else {
            VideoCodecKind::H264
        }
    }

    /// Starts screen capture and spawns the lazy encoder pump for `dto`.
    pub fn start_outbound(
        &self,
        dto: &VdoPublishStartDto,
        custom_bitrate_kbps: Option<u32>,
        codec: VideoCodecKind,
    ) -> Result<(), EmumbleError> {
        self.stop_outbound();

        let target_fps = preset_fps(&dto.preset);
        let capture_cfg = ScreenCaptureConfig {
            source_id: dto.source_id.clone(),
            target_fps,
            include_cursor: true,
            preferred_format: PixelFormat::Bgra8,
            persist_token: None,
        };
        let mut frame_rx = self
            .live_media
            .subscribe_frames()
            .ok_or_else(|| EmumbleError::Media("capture frame subscription unavailable".into()))?;
        self.live_media.start_capture_with_config(capture_cfg)?;

        let gen_id = self.outbound_gen.fetch_add(1, Ordering::AcqRel) + 1;
        let (cancel_tx, mut cancel_rx) = watch::channel(false);
        let media = Arc::clone(&self.live_media);
        let vdo = Arc::clone(&self.live_vdo);
        let event_tx = self.event_tx.clone();
        let waker = Arc::clone(&self.waker);
        let preset = dto.preset.clone();
        let backend = map_encoder_backend(dto.encoder);
        let configured = Arc::new(AtomicBool::new(false));

        let task = tokio::spawn(async move {
            while !*cancel_rx.borrow() {
                let maybe_frame = tokio::select! {
                    biased;
                    _ = cancel_rx.changed() => break,
                    f = frame_rx.recv() => f,
                };
                let Some(frame) = maybe_frame else {
                    break;
                };
                let m = Arc::clone(&media);
                let v = Arc::clone(&vdo);
                let preset_c = preset.clone();
                let cfg_flag = Arc::clone(&configured);
                let res = tokio::task::spawn_blocking(move || {
                    encode_and_push_frame(EncodeFrameArgs {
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
                    warn!(error = %err, "outbound video encoding failed");
                    let _ = event_tx.send(AppEvent::Notification {
                        level: NoticeLevel::Warning,
                        message: format!("Screen share video encoding warning: {err}"),
                    });
                    waker.wake();
                }
            }
        });

        *self.outbound.lock().unwrap_or_else(|e| e.into_inner()) =
            Some(OutboundState { cancel_tx, task });
        debug!(gen_id, ?codec, "started VdoMediaBridge outbound capture");
        Ok(())
    }

    /// Stops outbound screen capture and terminates the encoding loop.
    pub fn stop_outbound(&self) {
        self.outbound_gen.fetch_add(1, Ordering::AcqRel);
        if let Some(state) = self
            .outbound
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let _ = state.cancel_tx.send(true);
            state.task.abort();
        }
        let _ = self.live_media.stop_capture();
    }

    /// Releases the decoder and latest frame buffer for a closed or unsubscribed stream.
    pub fn cleanup_stream(&self, stream_id: &str) {
        self.decoders
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(stream_id);
        self.frame_store.remove(stream_id);
    }

    /// Releases all inbound stream decoders and decoded frame buffers.
    pub fn clear_all_streams(&self) {
        self.decoders
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        self.frame_store.clear();
    }
}

impl VdoKeyframeRequestSink for VdoMediaBridge {
    fn on_keyframe_requested(&self, stream_id: &str) {
        debug!(stream_id, "forwarding WebRTC PLI/FIR keyframe request");
        if let Err(err) = self.live_media.request_keyframe() {
            warn!(stream_id, error = %err, "request_keyframe failed");
        }
    }
}

impl VdoInboundVideoSink for VdoMediaBridge {
    fn on_video_frame(&self, frame: VdoInboundVideoPacket) {
        decode_inbound_packet(
            &self.live_media,
            &self.decoders,
            &self.frame_store,
            &self.event_tx,
            &*self.waker,
            frame,
        );
    }
}
