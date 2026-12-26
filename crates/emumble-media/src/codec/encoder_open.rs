//! FFmpeg encoder context construction, hardware upload setup, and WebRTC option tuning.

use emumble_core::error::EmumbleError;
use ffmpeg_next::Dictionary;
use ffmpeg_next::codec::{Context as CodecContext, encoder};
use ffmpeg_next::format::Pixel;
use tracing::{debug, warn};

use super::annexb::extract_annexb_sps_pps;
use super::hw_ffi::{self, VaapiUploadCtx};
use super::probe::{encoder_candidates, platform_encoder_order};
use crate::traits::{MediaError, VideoCodecKind, VideoEncoderBackend, VideoEncoderConfig};

pub(super) struct OpenedEncoder {
    pub(super) encoder: encoder::Video,
    pub(super) backend: VideoEncoderBackend,
    pub(super) sw_input_fmt: Pixel,
    pub(super) vaapi: Option<VaapiUploadCtx>,
    pub(super) sps_pps_annexb: Vec<u8>,
}

pub(super) fn open_encoder_with_fallback(
    config: &VideoEncoderConfig,
) -> Result<OpenedEncoder, EmumbleError> {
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
        false,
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
