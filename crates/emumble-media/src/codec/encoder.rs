//! FFmpeg hardware-accelerated and software video encoder with WebRTC low-latency tuning.

use std::collections::VecDeque;
use std::sync::Mutex;

use bytes::Bytes;
use emumble_core::error::EmumbleError;
use ffmpeg_next::codec::{Context as CodecContext, encoder};
use ffmpeg_next::format::Pixel;
use ffmpeg_next::{Dictionary, Error as FfmpegError, Packet, picture};
use tracing::{debug, warn};

use super::annexb::{
    contains_h264_idr, contains_h264_pps, contains_h264_sps, ensure_h264_annexb_packet,
    extract_annexb_sps_pps, extract_inband_h264_sps_pps,
};
use super::hw_ffi::{self, VaapiUploadCtx};
use super::probe::{encoder_candidates, init_ffmpeg, platform_encoder_order};
use super::sws::SwsScaler;
use crate::traits::{
    CapturedVideoFrame, EncodedVideoPacket, MediaError, VideoCodecKind, VideoEncoder,
    VideoEncoderBackend, VideoEncoderConfig, round_down_even,
};

struct OpenedEncoder {
    encoder: encoder::Video,
    backend: VideoEncoderBackend,
    sw_input_fmt: Pixel,
    vaapi: Option<VaapiUploadCtx>,
    sps_pps_annexb: Vec<u8>,
}

struct EncoderState {
    opened: OpenedEncoder,
    scaler: SwsScaler,
    force_next_keyframe: bool,
    last_input_dims: Option<(u32, u32)>,
    next_enc_pts: i64,
    pts_queue: VecDeque<(i64, u64)>,
}

/// FFmpeg video encoder supporting hardware backends with software fallback and mid-stream resize.
pub struct FfmpegVideoEncoder {
    config: VideoEncoderConfig,
    active_backend: VideoEncoderBackend,
    state: Mutex<EncoderState>,
}

impl std::fmt::Debug for FfmpegVideoEncoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FfmpegVideoEncoder")
            .field("codec", &self.config.codec)
            .field("backend", &self.active_backend)
            .field("width", &self.config.width)
            .field("height", &self.config.height)
            .field("fps", &self.config.fps)
            .field("bitrate_kbps", &self.config.bitrate_kbps)
            .finish()
    }
}

impl FfmpegVideoEncoder {
    /// Creates an FFmpeg video encoder for `config`, probing HW backends then software fallback.
    pub fn new(config: VideoEncoderConfig) -> Result<Self, EmumbleError> {
        config.validate()?;
        init_ffmpeg()?;
        let opened = open_encoder_with_fallback(&config)?;
        let active_backend = opened.backend;
        Ok(Self {
            config,
            active_backend,
            state: Mutex::new(EncoderState {
                opened,
                scaler: SwsScaler::new(),
                force_next_keyframe: true,
                last_input_dims: None,
                next_enc_pts: 0,
                pts_queue: VecDeque::new(),
            }),
        })
    }

    fn drain_packets_for(
        state: &mut EncoderState,
        config: &VideoEncoderConfig,
        out: &mut Vec<EncodedVideoPacket>,
    ) -> Result<(), EmumbleError> {
        let mut pkt = Packet::empty();
        loop {
            match state.opened.encoder.receive_packet(&mut pkt) {
                Ok(()) => {
                    let pts_us = resolve_pts_us(&mut state.pts_queue, pkt.pts());
                    let raw = pkt.data().unwrap_or(&[]);
                    let (data, is_keyframe) =
                        finalize_packet_payload(config, &mut state.opened, raw, pkt.is_key());
                    out.push(EncodedVideoPacket {
                        codec: config.codec,
                        backend: state.opened.backend,
                        data: Bytes::from(data),
                        pts_us,
                        dts_us: pts_us,
                        is_keyframe,
                        width: config.width,
                        height: config.height,
                    });
                }
                Err(FfmpegError::Other { errno }) if errno == ffmpeg_next::error::EAGAIN => break,
                Err(FfmpegError::Eof) => break,
                Err(err) => {
                    return Err(MediaError::EncoderUnavailable(format!(
                        "ffmpeg receive_packet failed: {err}"
                    ))
                    .into());
                }
            }
        }
        Ok(())
    }
}

impl VideoEncoder for FfmpegVideoEncoder {
    fn active_backend(&self) -> VideoEncoderBackend {
        self.active_backend
    }

    fn active_config(&self) -> &VideoEncoderConfig {
        &self.config
    }

    fn encode(
        &mut self,
        frame: &CapturedVideoFrame,
    ) -> Result<Vec<EncodedVideoPacket>, EmumbleError> {
        frame.meta.validate()?;
        let state = self.state.get_mut().unwrap_or_else(|p| p.into_inner());
        let mut packets = Vec::new();

        if let Some((prev_w, prev_h)) = state.last_input_dims
            && (frame.meta.width, frame.meta.height) != (prev_w, prev_h)
        {
            let new_w = round_down_even(frame.meta.width);
            let new_h = round_down_even(frame.meta.height);
            if new_w < 2 || new_h < 2 {
                return Err(MediaError::InvalidFrame(format!(
                    "resized frame {}x{} rounds down to invalid dimensions {new_w}x{new_h}",
                    frame.meta.width, frame.meta.height
                ))
                .into());
            }
            if (new_w, new_h) != (self.config.width, self.config.height) {
                let mut resized = self.config.clone();
                resized.width = new_w;
                resized.height = new_h;
                resized.validate()?;
                let reopened = open_encoder_with_fallback(&resized)?;
                flush_state(state, &self.config, &mut packets)?;
                state.opened = reopened;
                self.active_backend = state.opened.backend;
                self.config = resized;
                state.scaler.reset();
                state.pts_queue.clear();
                state.force_next_keyframe = true;
            }
        }
        state.last_input_dims = Some((frame.meta.width, frame.meta.height));

        let sw_frame = state.scaler.captured_to_av_frame(
            frame,
            state.opened.sw_input_fmt,
            self.config.width,
            self.config.height,
        )?;
        let mut enc_frame = match &state.opened.vaapi {
            Some(vaapi) => vaapi.upload(&sw_frame)?,
            None => sw_frame,
        };

        let enc_pts = state.next_enc_pts;
        state.next_enc_pts += 1;
        enc_frame.set_pts(Some(enc_pts));
        if state.force_next_keyframe {
            enc_frame.set_kind(picture::Type::I);
            hw_ffi::set_frame_keyframe_flag(&mut enc_frame);
            state.force_next_keyframe = false;
        }
        state.pts_queue.push_back((enc_pts, frame.meta.pts_us));

        state.opened.encoder.send_frame(&enc_frame).map_err(|err| {
            MediaError::EncoderUnavailable(format!("ffmpeg send_frame failed: {err}"))
        })?;
        Self::drain_packets_for(state, &self.config, &mut packets)?;
        Ok(packets)
    }

    fn request_keyframe(&mut self) {
        let state = self.state.get_mut().unwrap_or_else(|p| p.into_inner());
        state.force_next_keyframe = true;
    }

    fn reconfigure(&mut self, config: VideoEncoderConfig) -> Result<(), EmumbleError> {
        config.validate()?;
        let state = self.state.get_mut().unwrap_or_else(|p| p.into_inner());
        let mut discarded = Vec::new();
        let _ = flush_state(state, &self.config, &mut discarded);
        let reopened = open_encoder_with_fallback(&config)?;
        self.active_backend = reopened.backend;
        state.opened = reopened;
        self.config = config;
        state.scaler.reset();
        state.last_input_dims = None;
        state.pts_queue.clear();
        state.force_next_keyframe = true;
        Ok(())
    }

    fn flush(&mut self) -> Result<Vec<EncodedVideoPacket>, EmumbleError> {
        let state = self.state.get_mut().unwrap_or_else(|p| p.into_inner());
        let mut out = Vec::new();
        flush_state(state, &self.config, &mut out)?;
        Ok(out)
    }
}

fn flush_state(
    state: &mut EncoderState,
    config: &VideoEncoderConfig,
    out: &mut Vec<EncodedVideoPacket>,
) -> Result<(), EmumbleError> {
    match state.opened.encoder.send_eof() {
        Ok(()) | Err(FfmpegError::Eof) => {}
        Err(err) => {
            return Err(MediaError::EncoderUnavailable(format!(
                "ffmpeg encoder send_eof failed: {err}"
            ))
            .into());
        }
    }
    FfmpegVideoEncoder::drain_packets_for(state, config, out)?;
    state.pts_queue.clear();
    Ok(())
}

fn resolve_pts_us(pts_queue: &mut VecDeque<(i64, u64)>, enc_pts: Option<i64>) -> u64 {
    if let Some(target) = enc_pts {
        while let Some(&(front_enc, _)) = pts_queue.front() {
            if front_enc < target {
                pts_queue.pop_front();
            } else {
                break;
            }
        }
        if let Some(&(front_enc, front_us)) = pts_queue.front()
            && front_enc == target
        {
            pts_queue.pop_front();
            return front_us;
        }
    }
    pts_queue.pop_front().map_or(0, |(_, us)| us)
}

fn finalize_packet_payload(
    config: &VideoEncoderConfig,
    opened: &mut OpenedEncoder,
    raw: &[u8],
    pkt_is_key: bool,
) -> (Vec<u8>, bool) {
    if config.codec != VideoCodecKind::H264 {
        return (raw.to_vec(), pkt_is_key);
    }
    let annexb = ensure_h264_annexb_packet(raw);
    let has_sps = contains_h264_sps(&annexb);
    let has_pps = contains_h264_pps(&annexb);
    if has_sps && has_pps {
        let cached = extract_inband_h264_sps_pps(&annexb);
        if !cached.is_empty() {
            opened.sps_pps_annexb = cached;
        }
    }
    let is_key = pkt_is_key || contains_h264_idr(&annexb);
    if is_key
        && config.repeat_headers
        && (!has_sps || !has_pps)
        && !opened.sps_pps_annexb.is_empty()
    {
        let mut combined = Vec::with_capacity(opened.sps_pps_annexb.len() + annexb.len());
        combined.extend_from_slice(&opened.sps_pps_annexb);
        combined.extend_from_slice(&annexb);
        return (combined, true);
    }
    (annexb, is_key)
}

fn open_encoder_with_fallback(config: &VideoEncoderConfig) -> Result<OpenedEncoder, EmumbleError> {
    let backends: &[VideoEncoderBackend] = if config.backend == VideoEncoderBackend::Auto {
        platform_encoder_order()
    } else {
        std::slice::from_ref(&config.backend)
    };

    let mut errors = Vec::new();
    for &backend in backends {
        for &name in encoder_candidates(config.codec, backend) {
            match try_open_encoder(name, backend, config) {
                Ok(opened) => {
                    debug!(
                        encoder = name,
                        ?backend,
                        codec = ?config.codec,
                        width = config.width,
                        height = config.height,
                        "opened FFmpeg video encoder"
                    );
                    return Ok(opened);
                }
                Err(err) => {
                    warn!(encoder = name, ?backend, %err, "encoder candidate unavailable");
                    errors.push(format!("{name}: {err}"));
                }
            }
        }
    }

    Err(MediaError::EncoderUnavailable(format!(
        "no usable {:?} encoder for {:?} ({})",
        config.codec,
        config.backend,
        errors.join("; ")
    ))
    .into())
}

fn try_open_encoder(
    name: &str,
    backend: VideoEncoderBackend,
    config: &VideoEncoderConfig,
) -> Result<OpenedEncoder, EmumbleError> {
    let codec = encoder::find_by_name(name).ok_or_else(|| {
        MediaError::EncoderUnavailable(format!("encoder {name} not built into FFmpeg"))
    })?;
    let mut ctx = CodecContext::new_with_codec(codec);

    let (vaapi, ctx_pix_fmt, sw_input_fmt) = if backend == VideoEncoderBackend::Vaapi {
        let upload = VaapiUploadCtx::new(config.width, config.height)?;
        upload.attach(&mut ctx);
        (Some(upload), Pixel::VAAPI, Pixel::NV12)
    } else if backend.is_hardware() {
        (None, Pixel::NV12, Pixel::NV12)
    } else {
        (None, Pixel::YUV420P, Pixel::YUV420P)
    };

    let bitrate_bps = i64::from(config.bitrate_kbps) * 1_000;
    let gop = config
        .fps
        .saturating_mul(config.keyframe_interval_secs)
        .max(1);
    hw_ffi::configure_encoder_context(
        &mut ctx,
        bitrate_bps,
        config.fps,
        config.max_b_frames,
        gop,
        config.zero_latency,
    );

    let mut video = ctx.encoder().video().map_err(|err| {
        MediaError::EncoderUnavailable(format!("encoder context setup failed for {name}: {err}"))
    })?;
    video.set_width(config.width);
    video.set_height(config.height);
    video.set_format(ctx_pix_fmt);

    let opts = build_encoder_options(name, config);
    let opened = video.open_as_with(codec, opts).map_err(|err| {
        MediaError::EncoderUnavailable(format!("avcodec_open2 failed for {name}: {err}"))
    })?;
    let sps_pps_annexb = if config.codec == VideoCodecKind::H264 {
        extract_annexb_sps_pps(opened.extradata())
    } else {
        Vec::new()
    };

    Ok(OpenedEncoder {
        encoder: opened,
        backend,
        sw_input_fmt,
        vaapi,
        sps_pps_annexb,
    })
}

fn build_encoder_options(name: &str, config: &VideoEncoderConfig) -> Dictionary<'static> {
    let mut opts = Dictionary::new();
    match name {
        "libx264" => {
            opts.set("preset", "veryfast");
            if config.zero_latency {
                opts.set("tune", "zerolatency");
            }
            opts.set("profile", "baseline");
            opts.set("annexb", "1");
            opts.set("scenecut", "0");
            if config.repeat_headers {
                opts.set("repeat-headers", "1");
            }
        }
        "libopenh264" => {
            opts.set("profile", "constrained_baseline");
            opts.set("rc_mode", "bitrate");
        }
        "h264_nvenc" => {
            opts.set("preset", "p1");
            if config.zero_latency {
                opts.set("tune", "ull");
                opts.set("zerolatency", "1");
            }
            opts.set("rc", "cbr");
            opts.set("profile", "baseline");
        }
        "h264_vaapi" => {
            opts.set("rc_mode", "CBR");
            opts.set("profile", "constrained_baseline");
        }
        "h264_qsv" => {
            opts.set("preset", "veryfast");
            opts.set("look_ahead", "0");
            opts.set("profile", "baseline");
        }
        "h264_amf" => {
            if config.zero_latency {
                opts.set("usage", "ultralowlatency");
            }
            opts.set("rc", "cbr");
            opts.set("profile", "constrained_baseline");
        }
        "h264_mf" => {
            opts.set("rate_control", "cbr");
            opts.set("scenario", "live_streaming");
            if config.zero_latency {
                opts.set("low_latency", "1");
            }
        }
        "libvpx" | "libvpx-vp9" => {
            opts.set("deadline", "realtime");
            opts.set("cpu-used", if name == "libvpx" { "8" } else { "6" });
            opts.set("lag-in-frames", "0");
            opts.set("error-resilient", "1");
            opts.set("end-usage", "cbr");
        }
        "libaom-av1" => {
            opts.set("usage", "realtime");
            opts.set("cpu-used", "8");
            opts.set("lag-in-frames", "0");
        }
        "libsvtav1" => {
            opts.set("preset", "10");
        }
        _ => {}
    }
    opts
}
