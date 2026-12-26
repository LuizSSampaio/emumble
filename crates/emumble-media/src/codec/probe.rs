//! Non-panicking FFmpeg initialization and hardware/software codec capability probing.

use std::sync::OnceLock;

use emumble_core::error::EmumbleError;
use ffmpeg_next::codec::Id;

use super::hw_ffi::{self, HwDeviceKind};
use crate::traits::{
    EncoderCapability, MediaError, VideoCodecKind, VideoDecoderBackend, VideoEncoderBackend,
};

static FFMPEG_INIT_RESULT: OnceLock<Result<(), String>> = OnceLock::new();

/// Initializes FFmpeg once in a thread-safe, non-panicking manner.
pub fn init_ffmpeg() -> Result<(), EmumbleError> {
    match FFMPEG_INIT_RESULT.get_or_init(|| {
        ffmpeg_next::init()
            .map(|()| hw_ffi::set_log_level_error())
            .map_err(|err| err.to_string())
    }) {
        Ok(()) => Ok(()),
        Err(msg) => {
            Err(MediaError::BackendUnavailable(format!("ffmpeg init failed: {msg}")).into())
        }
    }
}

/// Platform-ordered encoder backend fallback list.
pub(crate) const fn platform_encoder_order() -> &'static [VideoEncoderBackend] {
    #[cfg(target_os = "linux")]
    {
        VideoEncoderBackend::fallback_order_for_linux()
    }
    #[cfg(target_os = "windows")]
    {
        VideoEncoderBackend::fallback_order_for_windows()
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        &[VideoEncoderBackend::Software]
    }
}

/// Platform-ordered decoder backend fallback list.
pub(crate) const fn platform_decoder_order() -> &'static [VideoDecoderBackend] {
    #[cfg(target_os = "linux")]
    {
        VideoDecoderBackend::fallback_order_for_linux()
    }
    #[cfg(target_os = "windows")]
    {
        VideoDecoderBackend::fallback_order_for_windows()
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        &[VideoDecoderBackend::Software]
    }
}

/// Maps `(codec, backend)` to ordered FFmpeg encoder names to attempt.
pub(crate) const fn encoder_candidates(
    codec: VideoCodecKind,
    backend: VideoEncoderBackend,
) -> &'static [&'static str] {
    match (codec, backend) {
        (VideoCodecKind::H264, VideoEncoderBackend::Nvenc) => &["h264_nvenc"],
        (VideoCodecKind::H264, VideoEncoderBackend::Vaapi) => &["h264_vaapi"],
        (VideoCodecKind::H264, VideoEncoderBackend::Qsv) => &["h264_qsv"],
        (VideoCodecKind::H264, VideoEncoderBackend::Amf) => &["h264_amf"],
        (VideoCodecKind::H264, VideoEncoderBackend::MediaFoundation) => &["h264_mf"],
        (VideoCodecKind::H264, VideoEncoderBackend::Software) => &["libx264", "libopenh264"],
        (VideoCodecKind::Vp8, VideoEncoderBackend::Vaapi) => &["vp8_vaapi"],
        (VideoCodecKind::Vp8, VideoEncoderBackend::Qsv) => &["vp8_qsv"],
        (VideoCodecKind::Vp8, VideoEncoderBackend::Software) => &["libvpx"],
        (VideoCodecKind::Vp9, VideoEncoderBackend::Vaapi) => &["vp9_vaapi"],
        (VideoCodecKind::Vp9, VideoEncoderBackend::Qsv) => &["vp9_qsv"],
        (VideoCodecKind::Vp9, VideoEncoderBackend::Software) => &["libvpx-vp9"],
        (VideoCodecKind::Av1, VideoEncoderBackend::Nvenc) => &["av1_nvenc"],
        (VideoCodecKind::Av1, VideoEncoderBackend::Vaapi) => &["av1_vaapi"],
        (VideoCodecKind::Av1, VideoEncoderBackend::Qsv) => &["av1_qsv"],
        (VideoCodecKind::Av1, VideoEncoderBackend::Amf) => &["av1_amf"],
        (VideoCodecKind::Av1, VideoEncoderBackend::Software) => &["libaom-av1", "libsvtav1"],
        _ => &[],
    }
}

pub(crate) const fn codec_id_for(codec: VideoCodecKind) -> Id {
    match codec {
        VideoCodecKind::H264 => Id::H264,
        VideoCodecKind::Vp8 => Id::VP8,
        VideoCodecKind::Vp9 => Id::VP9,
        VideoCodecKind::Av1 => Id::AV1,
    }
}

pub(crate) const fn decoder_hw_kind(backend: VideoDecoderBackend) -> Option<HwDeviceKind> {
    match backend {
        VideoDecoderBackend::NvdecCuda => Some(HwDeviceKind::NvencCuda),
        VideoDecoderBackend::Vaapi => Some(HwDeviceKind::Vaapi),
        VideoDecoderBackend::D3d11va => Some(HwDeviceKind::D3d11va),
        VideoDecoderBackend::Dxva2 => Some(HwDeviceKind::Dxva2),
        VideoDecoderBackend::Auto | VideoDecoderBackend::Software => None,
    }
}

const fn encoder_hw_kind(backend: VideoEncoderBackend) -> Option<HwDeviceKind> {
    match backend {
        VideoEncoderBackend::Nvenc => Some(HwDeviceKind::NvencCuda),
        VideoEncoderBackend::Vaapi => Some(HwDeviceKind::Vaapi),
        VideoEncoderBackend::Qsv => Some(HwDeviceKind::Qsv),
        VideoEncoderBackend::Amf | VideoEncoderBackend::MediaFoundation => {
            Some(HwDeviceKind::D3d11va)
        }
        VideoEncoderBackend::Auto | VideoEncoderBackend::Software => None,
    }
}

#[derive(Default)]
struct HwProbeCache {
    cuda: Option<bool>,
    vaapi: Option<bool>,
    qsv: Option<bool>,
    d3d11: Option<bool>,
    dxva2: Option<bool>,
}

impl HwProbeCache {
    fn is_available(&mut self, kind: HwDeviceKind) -> bool {
        let slot = match kind {
            HwDeviceKind::NvencCuda => &mut self.cuda,
            HwDeviceKind::Vaapi => &mut self.vaapi,
            HwDeviceKind::Qsv => &mut self.qsv,
            HwDeviceKind::D3d11va => &mut self.d3d11,
            HwDeviceKind::Dxva2 => &mut self.dxva2,
        };
        *slot.get_or_insert_with(|| hw_ffi::probe_hw_device(kind))
    }
}

/// Probes available FFmpeg video encoder capabilities without panicking.
///
/// Hardware encoder entries validate `av_hwdevice_ctx_create` before reporting `available = true`.
pub fn probe_encoder_capabilities() -> Vec<EncoderCapability> {
    if init_ffmpeg().is_err() {
        return Vec::new();
    }

    let mut hw_cache = HwProbeCache::default();
    let mut caps = Vec::new();
    let codecs = [
        VideoCodecKind::H264,
        VideoCodecKind::Vp8,
        VideoCodecKind::Vp9,
        VideoCodecKind::Av1,
    ];

    for codec in codecs {
        for &backend in platform_encoder_order() {
            for &name in encoder_candidates(codec, backend) {
                if ffmpeg_next::encoder::find_by_name(name).is_none() {
                    continue;
                }
                let available = match encoder_hw_kind(backend) {
                    Some(hw_kind) => hw_cache.is_available(hw_kind),
                    None => true,
                };
                caps.push(EncoderCapability {
                    codec,
                    backend,
                    encoder_name: name.to_owned(),
                    hardware_accelerated: backend.is_hardware(),
                    available,
                    max_width: 4_096,
                    max_height: 4_096,
                    max_fps: 120,
                    supports_low_latency: true,
                    supports_zero_b_frames: true,
                });
            }
        }
    }
    caps
}

/// Probes available FFmpeg video decoder backends per codec without panicking.
pub fn probe_decoder_capabilities() -> Vec<(VideoCodecKind, VideoDecoderBackend, bool)> {
    if init_ffmpeg().is_err() {
        return Vec::new();
    }

    let mut hw_cache = HwProbeCache::default();
    let mut results = Vec::new();
    let codecs = [
        VideoCodecKind::H264,
        VideoCodecKind::Vp8,
        VideoCodecKind::Vp9,
        VideoCodecKind::Av1,
    ];

    for codec in codecs {
        let Some(ff_codec) = find_decoder_codec(codec) else {
            continue;
        };
        for &backend in platform_decoder_order() {
            let available = match decoder_hw_kind(backend) {
                Some(hw_kind) => {
                    hw_ffi::codec_supports_hw_device(&ff_codec, hw_kind)
                        && hw_cache.is_available(hw_kind)
                }
                None => true,
            };
            results.push((codec, backend, available));
        }
    }
    results
}

pub(crate) fn find_decoder_codec(codec: VideoCodecKind) -> Option<ffmpeg_next::Codec> {
    if codec == VideoCodecKind::Av1 {
        for name in ["libdav1d", "av1", "libaom-av1"] {
            if let Some(c) = ffmpeg_next::decoder::find_by_name(name) {
                return Some(c);
            }
        }
    }
    ffmpeg_next::decoder::find(codec_id_for(codec))
}
