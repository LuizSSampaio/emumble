//! Video encoder configuration mapping and per-stream inbound FFmpeg decoding helpers.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emumble_core::EmumbleError;
use emumble_core::config::{VdoEncoderPreference, VdoPreset};
use emumble_core::events::{AppEvent, UiWaker, VdoVideoCodecDto};
use emumble_media::{
    CapturedVideoFrame, FfmpegVideoDecoder, LiveMediaPipeline, MediaPipeline, VideoCodecKind,
    VideoDecoder, VideoDecoderBackend, VideoEncoderBackend, VideoEncoderConfig, VideoEncoderPreset,
    round_down_even,
};
use emumble_vdo::{LiveVdoCoordinator, VdoEncodedVideoFrame, VdoInboundVideoPacket, VdoVideoCodec};
use tokio::sync::mpsc;
use tracing::warn;

use super::VdoDecodedFrameStore;

const KEYFRAME_REQUEST_COOLDOWN: Duration = Duration::from_millis(250);

pub(super) struct DecoderSlot {
    pub(super) codec: VideoCodecKind,
    pub(super) decoder: FfmpegVideoDecoder,
    pub(super) awaiting_keyframe: bool,
    pub(super) last_kf_req: Option<Instant>,
}

pub(super) struct EncodeFrameArgs<'a> {
    pub(super) gen_id: u64,
    pub(super) outbound_gen: &'a std::sync::atomic::AtomicU64,
    pub(super) media: &'a LiveMediaPipeline,
    pub(super) vdo: &'a LiveVdoCoordinator,
    pub(super) frame: &'a CapturedVideoFrame,
    pub(super) configured: &'a AtomicBool,
    pub(super) codec: VideoCodecKind,
    pub(super) backend: VideoEncoderBackend,
    pub(super) preset: &'a VdoPreset,
    pub(super) custom_bitrate_kbps: Option<u32>,
}

pub(super) fn encode_and_push_frame(args: EncodeFrameArgs<'_>) -> Result<(), EmumbleError> {
    let EncodeFrameArgs {
        gen_id,
        outbound_gen,
        media,
        vdo,
        frame,
        configured,
        codec,
        backend,
        preset,
        custom_bitrate_kbps,
    } = args;
    if outbound_gen.load(Ordering::Acquire) != gen_id {
        return Ok(());
    }
    if !configured.load(Ordering::Acquire) {
        let cfg = build_encoder_config(
            codec,
            backend,
            preset,
            custom_bitrate_kbps,
            frame.meta.width,
            frame.meta.height,
        )?;
        if outbound_gen.load(Ordering::Acquire) != gen_id {
            return Ok(());
        }
        media.configure_encoder(cfg)?;
        configured.store(true, Ordering::Release);
    }
    if outbound_gen.load(Ordering::Acquire) != gen_id {
        return Ok(());
    }
    let duration_us = 1_000_000 / u64::from(preset_fps(preset).max(1));
    let packets = media.encode_frame(frame)?;
    for pkt in packets {
        if outbound_gen.load(Ordering::Acquire) != gen_id {
            return Ok(());
        }
        vdo.push_video_frame(VdoEncodedVideoFrame {
            codec: media_to_vdo_codec(pkt.codec),
            data: pkt.data,
            pts_us: pkt.pts_us,
            is_keyframe: pkt.is_keyframe,
            width: pkt.width,
            height: pkt.height,
            duration_us,
        })?;
    }
    Ok(())
}

pub(super) fn decode_inbound_packet(
    live_media: &LiveMediaPipeline,
    live_vdo: &LiveVdoCoordinator,
    decoders: &Mutex<HashMap<String, Arc<Mutex<DecoderSlot>>>>,
    frame_store: &VdoDecodedFrameStore,
    event_tx: &mpsc::UnboundedSender<AppEvent>,
    waker: &dyn UiWaker,
    frame: VdoInboundVideoPacket,
) {
    let codec_kind = vdo_to_media_codec(frame.codec);
    let slot_arc = {
        let mut guard = decoders.lock().unwrap_or_else(|e| e.into_inner());
        let needs_init = guard
            .get(&frame.stream_id)
            .is_none_or(|arc| arc.lock().unwrap_or_else(|e| e.into_inner()).codec != codec_kind);
        if needs_init {
            match live_media.create_decoder(codec_kind, VideoDecoderBackend::Auto) {
                Ok(decoder) => {
                    let arc = Arc::new(Mutex::new(DecoderSlot {
                        codec: codec_kind,
                        decoder,
                        awaiting_keyframe: frame.codec != VdoVideoCodec::Av1,
                        last_kf_req: None,
                    }));
                    guard.insert(frame.stream_id.clone(), Arc::clone(&arc));
                    arc
                }
                Err(err) => {
                    warn!(stream_id = %frame.stream_id, error = %err, "failed to create video decoder");
                    return;
                }
            }
        } else {
            Arc::clone(guard.get(&frame.stream_id).expect("decoder present"))
        }
    };

    let decoded = {
        let mut slot = slot_arc.lock().unwrap_or_else(|e| e.into_inner());
        if slot.awaiting_keyframe && !frame.is_keyframe && frame.codec != VdoVideoCodec::Av1 {
            request_kf_rate_limited(live_vdo, &mut slot, &frame.stream_id);
            return;
        }
        if frame.is_keyframe {
            slot.awaiting_keyframe = false;
        }
        match slot.decoder.decode(&frame.access_unit, frame.pts_us) {
            Ok(frames) => frames,
            Err(err) => {
                warn!(stream_id = %frame.stream_id, error = %err, "inbound video decode failed");
                slot.awaiting_keyframe = frame.codec != VdoVideoCodec::Av1;
                request_kf_rate_limited(live_vdo, &mut slot, &frame.stream_id);
                return;
            }
        }
    };

    let still_active = decoders
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&frame.stream_id)
        .is_some_and(|cur| Arc::ptr_eq(cur, &slot_arc));
    if !still_active {
        return;
    }

    for out_frame in decoded {
        let width = out_frame.width;
        let height = out_frame.height;
        let pts_us = out_frame.pts_us;
        frame_store.insert(frame.stream_id.clone(), out_frame);
        let _ = event_tx.send(AppEvent::VdoStreamFrameAvailable {
            stream_id: frame.stream_id.clone(),
            width,
            height,
            pts_us,
        });
        waker.wake();
    }
}

fn request_kf_rate_limited(live_vdo: &LiveVdoCoordinator, slot: &mut DecoderSlot, stream_id: &str) {
    let now = Instant::now();
    if slot
        .last_kf_req
        .is_none_or(|at| now.duration_since(at) >= KEYFRAME_REQUEST_COOLDOWN)
    {
        slot.last_kf_req = Some(now);
        live_vdo.request_remote_keyframe(stream_id);
    }
}

/// Builds a validated [`VideoEncoderConfig`] from the first captured frame dimensions.
pub fn build_encoder_config(
    codec: VideoCodecKind,
    backend: VideoEncoderBackend,
    preset: &VdoPreset,
    custom_bitrate_kbps: Option<u32>,
    raw_width: u32,
    raw_height: u32,
) -> Result<VideoEncoderConfig, EmumbleError> {
    let even_w = round_down_even(raw_width).max(2);
    let even_h = round_down_even(raw_height).max(2);
    let media_preset = match *preset {
        VdoPreset::P720_30 => VideoEncoderPreset::P720_30,
        VdoPreset::P720_60 => VideoEncoderPreset::P720_60,
        VdoPreset::P1080_30 => VideoEncoderPreset::P1080_30,
        VdoPreset::P1080_60 => VideoEncoderPreset::P1080_60,
        VdoPreset::Source => VideoEncoderPreset::Source,
        VdoPreset::Custom { bitrate_kbps } => VideoEncoderPreset::Custom {
            width: even_w,
            height: even_h,
            fps: 30,
            bitrate_kbps,
        },
    };
    let mut cfg = VideoEncoderConfig::from_preset(codec, backend, media_preset, even_w, even_h)?;
    if !matches!(preset, VdoPreset::Custom { .. })
        && let Some(override_kbps) = custom_bitrate_kbps
    {
        cfg.bitrate_kbps = override_kbps;
        cfg.validate()?;
    }
    Ok(cfg)
}

pub(super) fn preset_fps(preset: &VdoPreset) -> u32 {
    match preset {
        VdoPreset::P720_30 | VdoPreset::P1080_30 | VdoPreset::Custom { .. } => 30,
        VdoPreset::P720_60 | VdoPreset::P1080_60 | VdoPreset::Source => 60,
    }
}

pub(super) fn map_encoder_backend(pref: VdoEncoderPreference) -> VideoEncoderBackend {
    match pref {
        VdoEncoderPreference::Auto => VideoEncoderBackend::Auto,
        VdoEncoderPreference::Nvenc => VideoEncoderBackend::Nvenc,
        VdoEncoderPreference::Vaapi => VideoEncoderBackend::Vaapi,
        VdoEncoderPreference::Qsv => VideoEncoderBackend::Qsv,
        VdoEncoderPreference::Amf => VideoEncoderBackend::Amf,
        VdoEncoderPreference::MediaFoundation => VideoEncoderBackend::MediaFoundation,
        VdoEncoderPreference::Software => VideoEncoderBackend::Software,
    }
}

pub(super) fn dto_to_codec_kind(dto: VdoVideoCodecDto) -> VideoCodecKind {
    match dto {
        VdoVideoCodecDto::H264 => VideoCodecKind::H264,
        VdoVideoCodecDto::Vp8 => VideoCodecKind::Vp8,
        VdoVideoCodecDto::Vp9 => VideoCodecKind::Vp9,
        VdoVideoCodecDto::Av1 => VideoCodecKind::Av1,
    }
}

/// Converts [`VideoCodecKind`] (`emumble-media`) to [`VdoVideoCodec`] (`emumble-vdo`).
pub fn media_to_vdo_codec(kind: VideoCodecKind) -> VdoVideoCodec {
    match kind {
        VideoCodecKind::H264 => VdoVideoCodec::H264,
        VideoCodecKind::Vp8 => VdoVideoCodec::Vp8,
        VideoCodecKind::Vp9 => VdoVideoCodec::Vp9,
        VideoCodecKind::Av1 => VdoVideoCodec::Av1,
    }
}

fn vdo_to_media_codec(codec: VdoVideoCodec) -> VideoCodecKind {
    match codec {
        VdoVideoCodec::H264 => VideoCodecKind::H264,
        VdoVideoCodec::Vp8 => VideoCodecKind::Vp8,
        VdoVideoCodec::Vp9 => VideoCodecKind::Vp9,
        VdoVideoCodec::Av1 => VideoCodecKind::Av1,
    }
}
