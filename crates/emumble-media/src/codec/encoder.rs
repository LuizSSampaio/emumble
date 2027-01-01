//! FFmpeg hardware-accelerated and software video encoder with WebRTC low-latency tuning.

use std::collections::VecDeque;
use std::sync::Mutex;

use bytes::Bytes;
use emumble_core::error::EmumbleError;
use ffmpeg_next::{Error as FfmpegError, Packet, picture};

use super::annexb::{
    contains_h264_idr, contains_h264_pps, contains_h264_sps, ensure_h264_annexb_packet,
    extract_inband_h264_sps_pps,
};
use super::encoder_open::{OpenedEncoder, open_encoder_with_fallback};
use super::hw_ffi;
use super::probe::init_ffmpeg;
use super::sws::SwsScaler;
use crate::traits::{
    CapturedVideoFrame, EncodedVideoPacket, MediaError, VideoCodecKind, VideoEncoder,
    VideoEncoderBackend, VideoEncoderConfig, round_down_even,
};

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
