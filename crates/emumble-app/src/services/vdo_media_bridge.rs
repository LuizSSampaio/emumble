//! Cross-domain video capture/encode/decode bridge between `LiveMediaPipeline` and `LiveVdoCoordinator`.

mod codec;
mod frame_store;
mod outbound;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use emumble_core::EmumbleError;
use emumble_core::config::VdoEncoderPreference;
use emumble_core::events::{AppEvent, UiWaker, VdoPublishStartDto, VdoVideoCodecDto};
use emumble_media::{LiveMediaPipeline, MediaPipeline, ScreenCaptureProvider, VideoCodecKind};
use emumble_vdo::{
    LiveVdoCoordinator, VdoInboundVideoPacket, VdoInboundVideoSink, VdoKeyframeRequestSink,
};
use tokio::sync::mpsc;
use tracing::{debug, warn};

pub use codec::{build_encoder_config, media_to_vdo_codec};
pub use frame_store::VdoDecodedFrameStore;

use self::codec::{DecoderSlot, decode_inbound_packet, dto_to_codec_kind};
use self::outbound::{CaptureEndedCb, OutboundState, build_capture_config, spawn_outbound_tasks};

/// Bridges outbound screen capture encoding and inbound video decoding for VDO.ninja streams.
pub struct VdoMediaBridge {
    live_media: Arc<LiveMediaPipeline>,
    live_vdo: Arc<LiveVdoCoordinator>,
    frame_store: Arc<VdoDecodedFrameStore>,
    event_tx: mpsc::UnboundedSender<AppEvent>,
    waker: Arc<dyn UiWaker>,
    outbound_gen: Arc<AtomicU64>,
    local_preview_paused: Arc<AtomicBool>,
    outbound: Mutex<Option<OutboundState>>,
    capture_ended_cb: Mutex<Option<CaptureEndedCb>>,
    decoders: Mutex<HashMap<String, Arc<Mutex<DecoderSlot>>>>,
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
            outbound_gen: Arc::new(AtomicU64::new(0)),
            local_preview_paused: Arc::new(AtomicBool::new(false)),
            outbound: Mutex::new(None),
            capture_ended_cb: Mutex::new(None),
            decoders: Mutex::new(HashMap::new()),
        }
    }

    pub fn frame_store(&self) -> &Arc<VdoDecodedFrameStore> {
        &self.frame_store
    }

    /// Pauses or resumes local sharer preview conversion without affecting remote viewers.
    pub fn set_local_preview_paused(&self, paused: bool) {
        self.local_preview_paused.store(paused, Ordering::Release);
    }

    /// Returns `true` when local sharer preview conversion is currently paused.
    pub fn is_local_preview_paused(&self) -> bool {
        self.local_preview_paused.load(Ordering::Acquire)
    }

    /// Registers a callback invoked when active capture ends unexpectedly (e.g. portal close).
    pub fn set_capture_ended_cb(&self, cb: Option<CaptureEndedCb>) {
        *self
            .capture_ended_cb
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = cb;
    }

    /// Selects the target video codec (explicit or probed `H264` -> `Vp8` fallback).
    pub fn resolve_codec(&self, requested: Option<VdoVideoCodecDto>) -> VideoCodecKind {
        self.resolve_codec_for(requested, VdoEncoderPreference::Auto)
    }

    /// Selects the target video codec honoring `preferred_encoder` software filtering.
    pub fn resolve_codec_for(
        &self,
        requested: Option<VdoVideoCodecDto>,
        preferred_encoder: VdoEncoderPreference,
    ) -> VideoCodecKind {
        if let Some(dto) = requested {
            return dto_to_codec_kind(dto);
        }
        let caps = self.live_media.encoder_capabilities();
        let sw_only = preferred_encoder == VdoEncoderPreference::Software;
        let matches = |codec| {
            caps.iter()
                .any(|c| c.available && c.codec == codec && (!sw_only || !c.hardware_accelerated))
        };
        if matches(VideoCodecKind::H264) {
            VideoCodecKind::H264
        } else if matches(VideoCodecKind::Vp8) {
            VideoCodecKind::Vp8
        } else {
            VideoCodecKind::H264
        }
    }

    /// Starts screen capture synchronously and spawns the lazy encoder pump for `dto`.
    pub fn start_outbound(
        &self,
        dto: &VdoPublishStartDto,
        stream_id: String,
        custom_bitrate_kbps: Option<u32>,
        codec: VideoCodecKind,
    ) -> Result<(), EmumbleError> {
        self.stop_outbound();
        let capture_cfg = build_capture_config(dto);
        let frame_rx = self
            .live_media
            .subscribe_frames()
            .ok_or_else(|| EmumbleError::Media("capture frame subscription unavailable".into()))?;
        let cap_event_rx = self.live_media.capture().subscribe_events();
        self.live_media.start_capture_with_config(capture_cfg)?;
        self.install_outbound(
            dto,
            stream_id,
            custom_bitrate_kbps,
            codec,
            0,
            frame_rx,
            cap_event_rx,
        );
        Ok(())
    }

    /// Starts screen capture on a blocking thread (safe for Wayland portals) and spawns pumps.
    pub async fn start_outbound_async(
        &self,
        dto: &VdoPublishStartDto,
        stream_id: String,
        custom_bitrate_kbps: Option<u32>,
        codec: VideoCodecKind,
        lifecycle_gen: u64,
    ) -> Result<(), EmumbleError> {
        self.stop_outbound();
        let capture_cfg = build_capture_config(dto);
        let frame_rx = self
            .live_media
            .subscribe_frames()
            .ok_or_else(|| EmumbleError::Media("capture frame subscription unavailable".into()))?;
        let cap_event_rx = self.live_media.capture().subscribe_events();
        let media = Arc::clone(&self.live_media);
        tokio::task::spawn_blocking(move || media.start_capture_with_config(capture_cfg))
            .await
            .map_err(|err| EmumbleError::Media(format!("capture startup task failed: {err}")))??;
        self.install_outbound(
            dto,
            stream_id,
            custom_bitrate_kbps,
            codec,
            lifecycle_gen,
            frame_rx,
            cap_event_rx,
        );
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn install_outbound(
        &self,
        dto: &VdoPublishStartDto,
        stream_id: String,
        custom_bitrate_kbps: Option<u32>,
        codec: VideoCodecKind,
        lifecycle_gen: u64,
        frame_rx: mpsc::Receiver<emumble_media::CapturedVideoFrame>,
        cap_event_rx: mpsc::Receiver<emumble_media::CaptureSessionEvent>,
    ) {
        let gen_id = self.outbound_gen.fetch_add(1, Ordering::AcqRel) + 1;
        let ended_cb = self
            .capture_ended_cb
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let state = spawn_outbound_tasks(outbound::OutboundSpawnArgs {
            gen_id,
            lifecycle_gen,
            outbound_gen: Arc::clone(&self.outbound_gen),
            stream_id,
            frame_store: Arc::clone(&self.frame_store),
            preview_paused: Arc::clone(&self.local_preview_paused),
            live_media: Arc::clone(&self.live_media),
            live_vdo: Arc::clone(&self.live_vdo),
            event_tx: self.event_tx.clone(),
            waker: Arc::clone(&self.waker),
            dto: dto.clone(),
            custom_bitrate_kbps,
            codec,
            frame_rx,
            cap_event_rx,
            ended_cb,
        });
        *self.outbound.lock().unwrap_or_else(|e| e.into_inner()) = Some(state);
        debug!(gen_id, ?codec, "started VdoMediaBridge outbound capture");
    }

    /// Stops outbound screen capture and terminates the encoding and event watcher loops.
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
            state.event_task.abort();
            self.frame_store.remove(&state.stream_id);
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
            &self.live_vdo,
            &self.decoders,
            &self.frame_store,
            &self.event_tx,
            &*self.waker,
            frame,
        );
    }
}
