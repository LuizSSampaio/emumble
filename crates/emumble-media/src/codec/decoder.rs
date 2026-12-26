//! FFmpeg video decoder supporting hardware acceleration with automatic software fallback.

use std::sync::Mutex;

use emumble_core::error::EmumbleError;
use ffmpeg_next::codec::{Context as CodecContext, decoder};
use ffmpeg_next::frame::Video;
use ffmpeg_next::{Error as FfmpegError, Packet};
use tracing::{debug, warn};

use super::hw_ffi::{self, HwDecodeCtx};
use super::probe::{decoder_hw_kind, find_decoder_codec, init_ffmpeg, platform_decoder_order};
use super::sws::SwsScaler;
use crate::traits::{
    DecodedVideoFrame, MediaError, VideoCodecKind, VideoDecoder, VideoDecoderBackend,
};

struct OpenedDecoder {
    decoder: decoder::Video,
    backend: VideoDecoderBackend,
    _hw_ctx: Option<HwDecodeCtx>,
}

struct DecoderState {
    opened: OpenedDecoder,
    scaler: SwsScaler,
}

/// FFmpeg video decoder producing tightly packed `RGBA8` [`DecodedVideoFrame`] payloads.
pub struct FfmpegVideoDecoder {
    codec: VideoCodecKind,
    active_backend: VideoDecoderBackend,
    state: Mutex<DecoderState>,
}

impl std::fmt::Debug for FfmpegVideoDecoder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FfmpegVideoDecoder")
            .field("codec", &self.codec)
            .field("backend", &self.active_backend)
            .finish()
    }
}

impl FfmpegVideoDecoder {
    /// Creates an FFmpeg video decoder for `codec`, probing `preferred` HW then software fallback.
    pub fn new(
        codec: VideoCodecKind,
        preferred: VideoDecoderBackend,
    ) -> Result<Self, EmumbleError> {
        init_ffmpeg()?;
        let opened = open_decoder_with_fallback(codec, preferred)?;
        let active_backend = opened.backend;
        Ok(Self {
            codec,
            active_backend,
            state: Mutex::new(DecoderState {
                opened,
                scaler: SwsScaler::new(),
            }),
        })
    }

    fn send_and_drain(
        state: &mut DecoderState,
        pkt: &Packet,
        fallback_pts_us: u64,
    ) -> Result<Vec<DecodedVideoFrame>, EmumbleError> {
        state.opened.decoder.send_packet(pkt).map_err(|err| {
            MediaError::BackendUnavailable(format!("ffmpeg send_packet failed: {err}"))
        })?;
        Self::drain_frames(state, fallback_pts_us)
    }

    fn drain_frames(
        state: &mut DecoderState,
        fallback_pts_us: u64,
    ) -> Result<Vec<DecodedVideoFrame>, EmumbleError> {
        let mut out = Vec::new();
        let mut frame = Video::empty();
        loop {
            match state.opened.decoder.receive_frame(&mut frame) {
                Ok(()) => {
                    let out_pts = frame
                        .pts()
                        .filter(|&p| p >= 0)
                        .map_or(fallback_pts_us, |p| p as u64);
                    let transferred = hw_ffi::transfer_hw_frame_to_sw(&frame)?;
                    let sw_frame = transferred.as_ref().unwrap_or(&frame);
                    out.push(state.scaler.decoded_to_rgba8(sw_frame, out_pts)?);
                }
                Err(FfmpegError::Other { errno }) if errno == ffmpeg_next::error::EAGAIN => break,
                Err(FfmpegError::Eof) => break,
                Err(err) => {
                    return Err(MediaError::BackendUnavailable(format!(
                        "ffmpeg receive_frame failed: {err}"
                    ))
                    .into());
                }
            }
        }
        Ok(out)
    }
}

impl VideoDecoder for FfmpegVideoDecoder {
    fn codec(&self) -> VideoCodecKind {
        self.codec
    }

    fn active_backend(&self) -> VideoDecoderBackend {
        self.active_backend
    }

    fn decode(
        &mut self,
        packet: &[u8],
        pts_us: u64,
    ) -> Result<Vec<DecodedVideoFrame>, EmumbleError> {
        if packet.is_empty() {
            return Ok(Vec::new());
        }
        let mut pkt = Packet::copy(packet);
        pkt.set_pts(Some(pts_us as i64));
        pkt.set_dts(Some(pts_us as i64));

        let state = self.state.get_mut().unwrap_or_else(|p| p.into_inner());
        match Self::send_and_drain(state, &pkt, pts_us) {
            Ok(frames) => Ok(frames),
            Err(err) if state.opened.backend.is_hardware() => {
                warn!(
                    codec = ?self.codec,
                    backend = ?state.opened.backend,
                    %err,
                    "hardware decode failed; falling back to software decoder"
                );
                state.opened = try_open_decoder(self.codec, VideoDecoderBackend::Software)?;
                self.active_backend = state.opened.backend;
                state.scaler.reset();
                Self::send_and_drain(state, &pkt, pts_us)
            }
            Err(err) => Err(err),
        }
    }

    fn flush(&mut self) -> Result<Vec<DecodedVideoFrame>, EmumbleError> {
        let state = self.state.get_mut().unwrap_or_else(|p| p.into_inner());
        match state.opened.decoder.send_eof() {
            Ok(()) | Err(FfmpegError::Eof) => {}
            Err(err) => {
                return Err(MediaError::BackendUnavailable(format!(
                    "ffmpeg decoder send_eof failed: {err}"
                ))
                .into());
            }
        }
        Self::drain_frames(state, 0)
    }
}

fn open_decoder_with_fallback(
    codec: VideoCodecKind,
    preferred: VideoDecoderBackend,
) -> Result<OpenedDecoder, EmumbleError> {
    let mut candidates = Vec::new();
    if preferred == VideoDecoderBackend::Auto {
        candidates.extend_from_slice(platform_decoder_order());
    } else {
        candidates.push(preferred);
        if preferred.is_hardware() {
            candidates.push(VideoDecoderBackend::Software);
        }
    }

    let mut errors = Vec::new();
    for backend in candidates {
        match try_open_decoder(codec, backend) {
            Ok(opened) => {
                debug!(?codec, ?backend, "opened FFmpeg video decoder");
                return Ok(opened);
            }
            Err(err) => {
                warn!(?codec, ?backend, %err, "decoder candidate unavailable");
                errors.push(format!("{backend:?}: {err}"));
            }
        }
    }

    Err(MediaError::BackendUnavailable(format!(
        "no usable {:?} decoder ({})",
        codec,
        errors.join("; ")
    ))
    .into())
}

fn try_open_decoder(
    codec_kind: VideoCodecKind,
    backend: VideoDecoderBackend,
) -> Result<OpenedDecoder, EmumbleError> {
    let ff_codec = find_decoder_codec(codec_kind).ok_or_else(|| {
        MediaError::BackendUnavailable(format!("decoder for {codec_kind:?} not built into FFmpeg"))
    })?;
    let mut ctx = CodecContext::new_with_codec(ff_codec);

    let hw_ctx = if let Some(hw_kind) = decoder_hw_kind(backend) {
        if !hw_ffi::codec_supports_hw_device(&ff_codec, hw_kind) {
            return Err(MediaError::BackendUnavailable(format!(
                "decoder {} does not support {backend:?}",
                ff_codec.name()
            ))
            .into());
        }
        let hw = HwDecodeCtx::new(hw_kind)?;
        hw.attach(&mut ctx);
        Some(hw)
    } else {
        None
    };

    let opened = ctx
        .decoder()
        .open_as(ff_codec)
        .and_then(|o| o.video())
        .map_err(|err| {
            MediaError::BackendUnavailable(format!(
                "decoder open failed for {codec_kind:?}/{backend:?}: {err}"
            ))
        })?;

    Ok(OpenedDecoder {
        decoder: opened,
        backend,
        _hw_ctx: hw_ctx,
    })
}
