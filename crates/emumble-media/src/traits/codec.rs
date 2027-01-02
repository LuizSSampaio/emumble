//! Video codec kinds, hardware/software backends, presets, encoder/decoder traits, and DTOs.

use std::sync::Arc;

use bytes::Bytes;
use emumble_core::error::EmumbleError;

use super::capture::{CapturedVideoFrame, PixelFormat};
use super::{
    DEFAULT_KEYFRAME_INTERVAL_SECS, MAX_BITRATE_KBPS, MAX_FPS, MAX_KEYFRAME_INTERVAL_SECS,
    MAX_VIDEO_DIMENSION, MIN_BITRATE_KBPS, MediaError,
};

/// Video codec families supported for encoding and decoding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VideoCodecKind {
    H264,
    Vp8,
    Vp9,
    Av1,
}

impl VideoCodecKind {
    /// Returns the canonical RFC/SDP codec name.
    pub const fn rfc_name(self) -> &'static str {
        match self {
            Self::H264 => "H264",
            Self::Vp8 => "VP8",
            Self::Vp9 => "VP9",
            Self::Av1 => "AV1",
        }
    }
}

/// Preferred or resolved video encoder backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum VideoEncoderBackend {
    #[default]
    Auto,
    Nvenc,
    Vaapi,
    Qsv,
    Amf,
    MediaFoundation,
    Software,
}

impl VideoEncoderBackend {
    /// Returns `true` when this variant names a specific hardware encoder backend.
    pub const fn is_hardware(self) -> bool {
        matches!(
            self,
            Self::Nvenc | Self::Vaapi | Self::Qsv | Self::Amf | Self::MediaFoundation
        )
    }

    /// Static encoder probe fallback order for Linux hosts.
    pub const fn fallback_order_for_linux() -> &'static [Self] {
        &[Self::Nvenc, Self::Vaapi, Self::Qsv, Self::Software]
    }

    /// Static encoder probe fallback order for Windows hosts.
    pub const fn fallback_order_for_windows() -> &'static [Self] {
        &[
            Self::Nvenc,
            Self::Qsv,
            Self::Amf,
            Self::MediaFoundation,
            Self::Software,
        ]
    }
}

/// Preferred or resolved video decoder backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum VideoDecoderBackend {
    #[default]
    Auto,
    NvdecCuda,
    Vaapi,
    D3d11va,
    Dxva2,
    Software,
}

impl VideoDecoderBackend {
    /// Returns `true` when this variant names a specific hardware decoder backend.
    pub const fn is_hardware(self) -> bool {
        matches!(
            self,
            Self::NvdecCuda | Self::Vaapi | Self::D3d11va | Self::Dxva2
        )
    }

    /// Static decoder probe fallback order for Linux hosts.
    pub const fn fallback_order_for_linux() -> &'static [Self] {
        &[Self::NvdecCuda, Self::Vaapi, Self::Software]
    }

    /// Static decoder probe fallback order for Windows hosts.
    pub const fn fallback_order_for_windows() -> &'static [Self] {
        &[Self::NvdecCuda, Self::D3d11va, Self::Dxva2, Self::Software]
    }
}

/// Reported capability descriptor for a probed video encoder backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncoderCapability {
    pub codec: VideoCodecKind,
    pub backend: VideoEncoderBackend,
    pub encoder_name: String,
    pub hardware_accelerated: bool,
    pub available: bool,
    pub max_width: u32,
    pub max_height: u32,
    pub max_fps: u32,
    pub supports_low_latency: bool,
    pub supports_zero_b_frames: bool,
}

/// Concrete resolution, frame rate, and bitrate resolved from a [`VideoEncoderPreset`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedVideoPreset {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_kbps: u32,
}

/// Screen-share quality presets exposed in the UI and encoder configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VideoEncoderPreset {
    P720_30,
    P720_60,
    P1080_30,
    P1080_60,
    Source,
    Custom {
        width: u32,
        height: u32,
        fps: u32,
        bitrate_kbps: u32,
    },
}

fn validate_range(label: &str, value: u32, min: u32, max: u32) -> Result<(), MediaError> {
    if value < min || value > max {
        return Err(MediaError::InvalidParameter(format!(
            "{label} {value} must be within {min}..={max}"
        )));
    }
    Ok(())
}

impl VideoEncoderPreset {
    /// Resolves this preset against the captured source dimensions.
    pub fn resolve(
        self,
        source_width: u32,
        source_height: u32,
    ) -> Result<ResolvedVideoPreset, MediaError> {
        let resolved = match self {
            Self::P720_30 => ResolvedVideoPreset {
                width: 1_280,
                height: 720,
                fps: 30,
                bitrate_kbps: 2_500,
            },
            Self::P720_60 => ResolvedVideoPreset {
                width: 1_280,
                height: 720,
                fps: 60,
                bitrate_kbps: 4_000,
            },
            Self::P1080_30 => ResolvedVideoPreset {
                width: 1_920,
                height: 1_080,
                fps: 30,
                bitrate_kbps: 4_500,
            },
            Self::P1080_60 => ResolvedVideoPreset {
                width: 1_920,
                height: 1_080,
                fps: 60,
                bitrate_kbps: 6_500,
            },
            Self::Source => {
                validate_range("source_width", source_width, 1, MAX_VIDEO_DIMENSION)?;
                validate_range("source_height", source_height, 1, MAX_VIDEO_DIMENSION)?;
                ResolvedVideoPreset {
                    width: source_width,
                    height: source_height,
                    fps: 60,
                    bitrate_kbps: 6_000,
                }
            }
            Self::Custom {
                width,
                height,
                fps,
                bitrate_kbps,
            } => {
                validate_range("custom width", width, 1, MAX_VIDEO_DIMENSION)?;
                validate_range("custom height", height, 1, MAX_VIDEO_DIMENSION)?;
                validate_range("custom fps", fps, 1, MAX_FPS)?;
                validate_range(
                    "custom bitrate_kbps",
                    bitrate_kbps,
                    MIN_BITRATE_KBPS,
                    MAX_BITRATE_KBPS,
                )?;
                ResolvedVideoPreset {
                    width,
                    height,
                    fps,
                    bitrate_kbps,
                }
            }
        };
        Ok(resolved)
    }
}

/// Low-latency WebRTC video encoder configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoEncoderConfig {
    pub codec: VideoCodecKind,
    pub backend: VideoEncoderBackend,
    pub preset: VideoEncoderPreset,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub bitrate_kbps: u32,
    pub max_b_frames: u32,
    pub zero_latency: bool,
    pub repeat_headers: bool,
    pub keyframe_interval_secs: u32,
}

impl VideoEncoderConfig {
    /// Builds a validated WebRTC-oriented encoder configuration from a quality preset.
    pub fn from_preset(
        codec: VideoCodecKind,
        backend: VideoEncoderBackend,
        preset: VideoEncoderPreset,
        source_width: u32,
        source_height: u32,
    ) -> Result<Self, MediaError> {
        let resolved = preset.resolve(source_width, source_height)?;
        let config = Self {
            codec,
            backend,
            preset,
            width: resolved.width,
            height: resolved.height,
            fps: resolved.fps,
            bitrate_kbps: resolved.bitrate_kbps,
            max_b_frames: 0,
            zero_latency: true,
            repeat_headers: true,
            keyframe_interval_secs: DEFAULT_KEYFRAME_INTERVAL_SECS,
        };
        config.validate()?;
        Ok(config)
    }

    /// Validates dimensions (even `2..=16_384`), frame rate, bitrate, and keyframe interval.
    pub fn validate(&self) -> Result<(), MediaError> {
        for (label, dim) in [
            ("encoder width", self.width),
            ("encoder height", self.height),
        ] {
            if !(2..=MAX_VIDEO_DIMENSION).contains(&dim) || !dim.is_multiple_of(2) {
                return Err(MediaError::InvalidParameter(format!(
                    "{label} {dim} must be even and within 2..={MAX_VIDEO_DIMENSION}"
                )));
            }
        }
        validate_range("encoder fps", self.fps, 1, MAX_FPS)?;
        validate_range(
            "encoder bitrate_kbps",
            self.bitrate_kbps,
            MIN_BITRATE_KBPS,
            MAX_BITRATE_KBPS,
        )?;
        validate_range(
            "keyframe_interval_secs",
            self.keyframe_interval_secs,
            1,
            MAX_KEYFRAME_INTERVAL_SECS,
        )?;
        Ok(())
    }
}

/// Compressed video packet emitted by a [`VideoEncoder`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodedVideoPacket {
    pub codec: VideoCodecKind,
    pub backend: VideoEncoderBackend,
    pub data: Bytes,
    pub pts_us: u64,
    pub dts_us: u64,
    pub is_keyframe: bool,
    pub width: u32,
    pub height: u32,
}

/// Decoded video frame in tightly packed `RGBA8` layout (`rgba8.len() == width * height * 4`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedVideoFrame {
    pub width: u32,
    pub height: u32,
    pub rgba8: Arc<[u8]>,
    pub pts_us: u64,
}

impl DecodedVideoFrame {
    /// Constructs and validates a tightly packed `RGBA8` decoded frame.
    pub fn new(width: u32, height: u32, rgba8: Arc<[u8]>, pts_us: u64) -> Result<Self, MediaError> {
        let stride = PixelFormat::Rgba8.min_row_stride(width)?;
        let expected = PixelFormat::Rgba8.required_buffer_bytes(width, height, stride)?;
        if rgba8.len() != expected {
            return Err(MediaError::InvalidFrame(format!(
                "decoded rgba8 length {} does not match expected {expected} bytes for {width}x{height}",
                rgba8.len()
            )));
        }
        Ok(Self {
            width,
            height,
            rgba8,
            pts_us,
        })
    }
}

/// Low-latency WebRTC video encoder boundary.
pub trait VideoEncoder: Send + Sync {
    /// Returns the resolved hardware or software backend currently in use.
    fn active_backend(&self) -> VideoEncoderBackend;

    /// Returns the active encoder configuration.
    fn active_config(&self) -> &VideoEncoderConfig;

    /// Encodes a captured frame, returning zero or more compressed packets.
    fn encode(
        &mut self,
        frame: &CapturedVideoFrame,
    ) -> Result<Vec<EncodedVideoPacket>, EmumbleError>;

    /// Requests that the next encoded frame be emitted as an intra/keyframe (PLI/FIR).
    fn request_keyframe(&mut self);

    /// Reconfigures the encoder (for example on dynamic bitrate or resolution changes).
    fn reconfigure(&mut self, config: VideoEncoderConfig) -> Result<(), EmumbleError>;

    /// Flushes any delayed packets from the encoder without tearing down external state.
    fn flush(&mut self) -> Result<Vec<EncodedVideoPacket>, EmumbleError>;
}

/// Low-latency WebRTC video decoder boundary producing tightly packed `RGBA8` frames.
pub trait VideoDecoder: Send + Sync {
    /// Returns the codec family decoded by this instance.
    fn codec(&self) -> VideoCodecKind;

    /// Returns the resolved hardware or software decoder backend currently in use.
    fn active_backend(&self) -> VideoDecoderBackend;

    /// Decodes a compressed packet into zero or more tightly packed `RGBA8` frames.
    fn decode(
        &mut self,
        packet: &[u8],
        pts_us: u64,
    ) -> Result<Vec<DecodedVideoFrame>, EmumbleError>;

    /// Flushes any buffered frames from the decoder.
    fn flush(&mut self) -> Result<Vec<DecodedVideoFrame>, EmumbleError>;
}
