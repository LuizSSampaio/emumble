//! Video encoder configuration mapping and inbound FFmpeg decoding helpers.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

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

pub(super) struct DecoderSlot {
    pub(super) codec: VideoCodecKind,
    pub(super) decoder: FfmpegVideoDecoder,
}

pub(super) struct EncodeFrameArgs<'a> {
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
        media,
        vdo,
        frame,
        configured,
        codec,
        backend,
        preset,
        custom_bitrate_kbps,
    } = args;
    if !configured.load(Ordering::Acquire) {
        let cfg = build_encoder_config(
            codec,
            backend,
            preset,
            custom_bitrate_kbps,
            frame.meta.width,
            frame.meta.height,
        )?;
        media.configure_encoder(cfg)?;
        configured.store(true, Ordering::Release);
    }
    let duration_us = 1_000_000 / u64::from(preset_fps(preset).max(1));
    let packets = media.encode_frame(frame)?;
    for pkt in packets {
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
    decoders: &Mutex<HashMap<String, DecoderSlot>>,
    frame_store: &VdoDecodedFrameStore,
    event_tx: &mpsc::UnboundedSender<AppEvent>,
    waker: &dyn UiWaker,
    frame: VdoInboundVideoPacket,
) {
    let codec_kind = vdo_to_media_codec(frame.codec);
    let decoded = {
        let mut guard = decoders.lock().unwrap_or_else(|e| e.into_inner());
        let needs_init = guard
            .get(&frame.stream_id)
            .is_none_or(|slot| slot.codec != codec_kind);
        if needs_init {
            match live_media.create_decoder(codec_kind, VideoDecoderBackend::Auto) {
                Ok(decoder) => {
                    guard.insert(
                        frame.stream_id.clone(),
                        DecoderSlot {
                            codec: codec_kind,
                            decoder,
                        },
                    );
                }
                Err(err) => {
                    warn!(stream_id = %frame.stream_id, error = %err, "failed to create video decoder");
                    return;
                }
            }
        }
        let slot = guard.get_mut(&frame.stream_id).expect("decoder inserted");
        match slot.decoder.decode(&frame.access_unit, frame.pts_us) {
            Ok(frames) => frames,
            Err(err) => {
                warn!(stream_id = %frame.stream_id, error = %err, "inbound video decode failed");
                return;
            }
        }
    };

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
