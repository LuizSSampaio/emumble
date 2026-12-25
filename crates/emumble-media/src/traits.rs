//! Screen/window capture, system audio loopback, video frame, and codec DTOs and traits.

use emumble_core::error::EmumbleError;
use thiserror::Error;

use crate::platform::MediaPlatformInfo;

/// Default loopback audio sample rate in Hz.
pub const LOOPBACK_SAMPLE_RATE_HZ: u32 = 48_000;
/// Default loopback audio channel count (stereo).
pub const LOOPBACK_CHANNELS: u16 = 2;
/// Default loopback audio frame duration in milliseconds.
pub const LOOPBACK_FRAME_MS: u32 = 10;
/// Default loopback audio frame size per channel (`48_000 Hz * 10 ms`).
pub const LOOPBACK_FRAME_SAMPLES_PER_CHANNEL: usize = 480;

/// Minimum accepted loopback audio sample rate in Hz.
pub const MIN_LOOPBACK_SAMPLE_RATE_HZ: u32 = 8_000;
/// Maximum accepted loopback audio sample rate in Hz.
pub const MAX_LOOPBACK_SAMPLE_RATE_HZ: u32 = 192_000;
/// Maximum accepted loopback audio channel count.
pub const MAX_LOOPBACK_CHANNELS: u16 = 8;
/// Minimum accepted loopback frame duration in milliseconds.
pub const MIN_LOOPBACK_FRAME_MS: u32 = 5;
/// Maximum accepted loopback frame duration in milliseconds.
pub const MAX_LOOPBACK_FRAME_MS: u32 = 100;

/// Maximum accepted video frame width or height in pixels.
pub const MAX_VIDEO_DIMENSION: u32 = 16_384;
/// Maximum accepted video frame rate in frames per second.
pub const MAX_FPS: u32 = 240;
/// Minimum accepted target video bitrate in kbps.
pub const MIN_BITRATE_KBPS: u32 = 100;
/// Maximum accepted target video bitrate in kbps.
pub const MAX_BITRATE_KBPS: u32 = 50_000;
/// Default keyframe interval in seconds for WebRTC screen sharing.
pub const DEFAULT_KEYFRAME_INTERVAL_SECS: u32 = 2;
/// Maximum accepted keyframe interval in seconds.
pub const MAX_KEYFRAME_INTERVAL_SECS: u32 = 60;

/// Minimum supported loopback audio gain multiplier.
pub const MIN_LOOPBACK_GAIN: f32 = 0.0;
/// Maximum supported loopback audio gain multiplier.
pub const MAX_LOOPBACK_GAIN: f32 = 2.0;

/// Errors produced by the media capture and codec domain crate.
#[derive(Debug, Error)]
pub enum MediaError {
    #[error("media pipeline operation is not yet implemented: {0}")]
    Unimplemented(&'static str),

    #[error("invalid media parameter: {0}")]
    InvalidParameter(String),

    #[error("invalid video frame descriptor: {0}")]
    InvalidFrame(String),

    #[error("capture source not found: {0}")]
    SourceNotFound(String),

    #[error("video encoder unavailable: {0}")]
    EncoderUnavailable(String),

    #[error("media backend unavailable: {0}")]
    BackendUnavailable(String),

    #[error("invalid media pipeline state: {0}")]
    InvalidState(String),
}

impl From<MediaError> for EmumbleError {
    fn from(err: MediaError) -> Self {
        Self::Media(err.to_string())
    }
}

/// Rounds a pixel dimension down to the nearest even integer.
pub const fn round_down_even(dim: u32) -> u32 {
    dim & !1
}

/// Validates that an identifier is non-empty after trimming and free of control characters.
pub fn validate_non_empty_id(field: &'static str, id: &str) -> Result<(), MediaError> {
    if id.trim().is_empty() || id.chars().any(char::is_control) {
        return Err(MediaError::InvalidParameter(format!(
            "{field} must be non-empty and free of control characters"
        )));
    }
    Ok(())
}

/// Validates that a loopback linear gain value is finite and within `0.0..=2.0`.
///
/// Normalizes `-0.0` to `+0.0`.
pub fn validate_loopback_gain(gain: f32) -> Result<f32, MediaError> {
    if !gain.is_finite() || !(MIN_LOOPBACK_GAIN..=MAX_LOOPBACK_GAIN).contains(&gain) {
        return Err(MediaError::InvalidParameter(format!(
            "loopback gain {gain} must be finite and within {MIN_LOOPBACK_GAIN}..={MAX_LOOPBACK_GAIN}"
        )));
    }
    Ok(if gain == 0.0 { 0.0 } else { gain })
}

/// Kind of capturable visual source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CaptureSourceKind {
    Monitor,
    Window,
}

/// Metadata describing an available monitor or application window source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaptureSourceInfo {
    pub id: String,
    pub title: String,
    pub kind: CaptureSourceKind,
    pub width: u32,
    pub height: u32,
}

/// Backwards-compatible alias matching the Phase 1 M1 API.
pub type CaptureSource = CaptureSourceInfo;

/// Configuration used when starting a screen or window capture session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenCaptureConfig {
    pub source_id: String,
    pub target_fps: u32,
    pub include_cursor: bool,
    pub preferred_format: PixelFormat,
    pub persist_token: Option<String>,
}

impl ScreenCaptureConfig {
    /// Creates a default 30 FPS screen capture configuration for `source_id`.
    pub fn new(source_id: impl Into<String>) -> Self {
        Self {
            source_id: source_id.into(),
            target_fps: 30,
            include_cursor: true,
            preferred_format: PixelFormat::Bgra8,
            persist_token: None,
        }
    }

    /// Validates capture source id, target FPS, and optional restore token.
    pub fn validate(&self) -> Result<(), MediaError> {
        validate_non_empty_id("source_id", &self.source_id)?;
        if self.target_fps == 0 || self.target_fps > MAX_FPS {
            return Err(MediaError::InvalidParameter(format!(
                "target_fps {} must be within 1..={MAX_FPS}",
                self.target_fps
            )));
        }
        if let Some(token) = &self.persist_token {
            validate_non_empty_id("persist_token", token)?;
        }
        Ok(())
    }
}

/// Pixel layout of captured or decoded video frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PixelFormat {
    Bgra8,
    Rgba8,
    Nv12,
}

impl PixelFormat {
    /// Returns `true` for packed single-plane RGB formats.
    pub const fn is_packed(self) -> bool {
        matches!(self, Self::Bgra8 | Self::Rgba8)
    }

    /// Computes the minimum valid row stride in bytes for a frame of the given `width`.
    pub fn min_row_stride(self, width: u32) -> Result<u32, MediaError> {
        if width == 0 || width > MAX_VIDEO_DIMENSION {
            return Err(MediaError::InvalidFrame(format!(
                "width {width} must be within 1..={MAX_VIDEO_DIMENSION}"
            )));
        }
        match self {
            Self::Bgra8 | Self::Rgba8 => width.checked_mul(4).ok_or_else(|| {
                MediaError::InvalidFrame("row stride overflows u32 for packed format".to_owned())
            }),
            Self::Nv12 => Ok(width),
        }
    }

    /// Computes the required buffer byte length using overflow-safe arithmetic.
    pub fn required_buffer_bytes(
        self,
        width: u32,
        height: u32,
        stride: u32,
    ) -> Result<usize, MediaError> {
        if width == 0 || width > MAX_VIDEO_DIMENSION {
            return Err(MediaError::InvalidFrame(format!(
                "width {width} must be within 1..={MAX_VIDEO_DIMENSION}"
            )));
        }
        if height == 0 || height > MAX_VIDEO_DIMENSION {
            return Err(MediaError::InvalidFrame(format!(
                "height {height} must be within 1..={MAX_VIDEO_DIMENSION}"
            )));
        }
        if matches!(self, Self::Nv12) && (!width.is_multiple_of(2) || !height.is_multiple_of(2)) {
            return Err(MediaError::InvalidFrame(format!(
                "nv12 dimensions {width}x{height} must both be even"
            )));
        }

        let min_stride = self.min_row_stride(width)?;
        if stride < min_stride {
            return Err(MediaError::InvalidFrame(format!(
                "stride {stride} is smaller than minimum row stride {min_stride}"
            )));
        }

        let stride_usize = usize::try_from(stride)
            .map_err(|_| MediaError::InvalidFrame("stride overflows usize".to_owned()))?;
        let height_usize = usize::try_from(height)
            .map_err(|_| MediaError::InvalidFrame("height overflows usize".to_owned()))?;

        match self {
            Self::Bgra8 | Self::Rgba8 => stride_usize.checked_mul(height_usize).ok_or_else(|| {
                MediaError::InvalidFrame("packed frame byte size overflows usize".to_owned())
            }),
            Self::Nv12 => {
                let total_rows = height_usize.checked_add(height_usize / 2).ok_or_else(|| {
                    MediaError::InvalidFrame("nv12 row count overflows usize".to_owned())
                })?;
                stride_usize.checked_mul(total_rows).ok_or_else(|| {
                    MediaError::InvalidFrame("nv12 frame byte size overflows usize".to_owned())
                })
            }
        }
    }
}

/// Metadata describing a video frame passing through the media pipeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoFrameMeta {
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub format: PixelFormat,
    pub pts_us: u64,
}

/// Backwards-compatible alias matching the Phase 1 M1 API.
pub type VideoFrameDescriptor = VideoFrameMeta;

impl VideoFrameMeta {
    /// Constructs and validates a video frame metadata descriptor.
    pub fn new(
        width: u32,
        height: u32,
        stride: u32,
        format: PixelFormat,
        pts_us: u64,
    ) -> Result<Self, MediaError> {
        let meta = Self {
            width,
            height,
            stride,
            format,
            pts_us,
        };
        meta.validate()?;
        Ok(meta)
    }

    /// Validates dimensions, format alignment rules, and row stride.
    pub fn validate(&self) -> Result<(), MediaError> {
        let _ = self.required_buffer_bytes()?;
        Ok(())
    }

    /// Computes the minimum buffer byte size required to store this frame.
    pub fn required_buffer_bytes(&self) -> Result<usize, MediaError> {
        self.format
            .required_buffer_bytes(self.width, self.height, self.stride)
    }

    /// Returns `true` for packed single-plane RGB formats.
    pub const fn is_packed(&self) -> bool {
        self.format.is_packed()
    }

    /// Returns the display aspect ratio (`width / height`) if both dimensions are positive.
    pub fn aspect_ratio(&self) -> Option<f32> {
        (self.width > 0 && self.height > 0).then_some(self.width as f32 / self.height as f32)
    }
}

/// Sample format for captured desktop/system loopback audio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LoopbackSampleFormat {
    #[default]
    F32,
    I16,
}

/// Metadata describing a desktop/system audio loopback or monitor source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoopbackSourceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub is_monitor: bool,
}

/// Configuration for continuous desktop/system audio loopback capture.
#[derive(Debug, Clone, PartialEq)]
pub struct LoopbackAudioConfig {
    pub device_id: Option<String>,
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub sample_format: LoopbackSampleFormat,
    pub frame_duration_ms: u32,
    pub silence_padding: bool,
    pub exclude_self_output: bool,
    pub gain: f32,
    pub muted: bool,
}

impl Default for LoopbackAudioConfig {
    fn default() -> Self {
        Self {
            device_id: None,
            sample_rate_hz: LOOPBACK_SAMPLE_RATE_HZ,
            channels: LOOPBACK_CHANNELS,
            sample_format: LoopbackSampleFormat::F32,
            frame_duration_ms: LOOPBACK_FRAME_MS,
            silence_padding: true,
            exclude_self_output: true,
            gain: 1.0,
            muted: false,
        }
    }
}

impl LoopbackAudioConfig {
    /// Validates loopback device id, sample rate, channel count, frame duration, and gain.
    pub fn validate(&self) -> Result<(), MediaError> {
        if let Some(device_id) = &self.device_id {
            validate_non_empty_id("device_id", device_id)?;
        }
        if !(MIN_LOOPBACK_SAMPLE_RATE_HZ..=MAX_LOOPBACK_SAMPLE_RATE_HZ)
            .contains(&self.sample_rate_hz)
        {
            return Err(MediaError::InvalidParameter(format!(
                "loopback sample_rate_hz {} must be within {MIN_LOOPBACK_SAMPLE_RATE_HZ}..={MAX_LOOPBACK_SAMPLE_RATE_HZ}",
                self.sample_rate_hz
            )));
        }
        if self.channels == 0 || self.channels > MAX_LOOPBACK_CHANNELS {
            return Err(MediaError::InvalidParameter(format!(
                "loopback channels {} must be within 1..={MAX_LOOPBACK_CHANNELS}",
                self.channels
            )));
        }
        if !(MIN_LOOPBACK_FRAME_MS..=MAX_LOOPBACK_FRAME_MS).contains(&self.frame_duration_ms) {
            return Err(MediaError::InvalidParameter(format!(
                "loopback frame_duration_ms {} must be within {MIN_LOOPBACK_FRAME_MS}..={MAX_LOOPBACK_FRAME_MS}",
                self.frame_duration_ms
            )));
        }
        let _ = validate_loopback_gain(self.gain)?;
        Ok(())
    }
}

/// Snapshot of system audio loopback capture activity and counters.
#[derive(Debug, Clone, PartialEq)]
pub struct LoopbackCaptureStatus {
    pub active: bool,
    pub device_id: Option<String>,
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub silence_frames_emitted: u64,
    pub captured_frames: u64,
    pub muted: bool,
    pub gain: f32,
}

impl Default for LoopbackCaptureStatus {
    fn default() -> Self {
        Self {
            active: false,
            device_id: None,
            sample_rate_hz: LOOPBACK_SAMPLE_RATE_HZ,
            channels: LOOPBACK_CHANNELS,
            silence_frames_emitted: 0,
            captured_frames: 0,
            muted: false,
            gain: 1.0,
        }
    }
}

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
                if source_width == 0 || source_width > MAX_VIDEO_DIMENSION {
                    return Err(MediaError::InvalidParameter(format!(
                        "source_width {source_width} must be within 1..={MAX_VIDEO_DIMENSION}"
                    )));
                }
                if source_height == 0 || source_height > MAX_VIDEO_DIMENSION {
                    return Err(MediaError::InvalidParameter(format!(
                        "source_height {source_height} must be within 1..={MAX_VIDEO_DIMENSION}"
                    )));
                }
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
                if width == 0 || width > MAX_VIDEO_DIMENSION {
                    return Err(MediaError::InvalidParameter(format!(
                        "custom width {width} must be within 1..={MAX_VIDEO_DIMENSION}"
                    )));
                }
                if height == 0 || height > MAX_VIDEO_DIMENSION {
                    return Err(MediaError::InvalidParameter(format!(
                        "custom height {height} must be within 1..={MAX_VIDEO_DIMENSION}"
                    )));
                }
                if fps == 0 || fps > MAX_FPS {
                    return Err(MediaError::InvalidParameter(format!(
                        "custom fps {fps} must be within 1..={MAX_FPS}"
                    )));
                }
                if !(MIN_BITRATE_KBPS..=MAX_BITRATE_KBPS).contains(&bitrate_kbps) {
                    return Err(MediaError::InvalidParameter(format!(
                        "custom bitrate_kbps {bitrate_kbps} must be within {MIN_BITRATE_KBPS}..={MAX_BITRATE_KBPS}"
                    )));
                }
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
        if self.width < 2 || self.width > MAX_VIDEO_DIMENSION || !self.width.is_multiple_of(2) {
            return Err(MediaError::InvalidParameter(format!(
                "encoder width {} must be even and within 2..={MAX_VIDEO_DIMENSION}",
                self.width
            )));
        }
        if self.height < 2 || self.height > MAX_VIDEO_DIMENSION || !self.height.is_multiple_of(2) {
            return Err(MediaError::InvalidParameter(format!(
                "encoder height {} must be even and within 2..={MAX_VIDEO_DIMENSION}",
                self.height
            )));
        }
        if self.fps == 0 || self.fps > MAX_FPS {
            return Err(MediaError::InvalidParameter(format!(
                "encoder fps {} must be within 1..={MAX_FPS}",
                self.fps
            )));
        }
        if !(MIN_BITRATE_KBPS..=MAX_BITRATE_KBPS).contains(&self.bitrate_kbps) {
            return Err(MediaError::InvalidParameter(format!(
                "encoder bitrate_kbps {} must be within {MIN_BITRATE_KBPS}..={MAX_BITRATE_KBPS}",
                self.bitrate_kbps
            )));
        }
        if self.keyframe_interval_secs == 0
            || self.keyframe_interval_secs > MAX_KEYFRAME_INTERVAL_SECS
        {
            return Err(MediaError::InvalidParameter(format!(
                "keyframe_interval_secs {} must be within 1..={MAX_KEYFRAME_INTERVAL_SECS}",
                self.keyframe_interval_secs
            )));
        }
        Ok(())
    }
}

/// Lifecycle state of the media capture/encoding pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MediaPipelineState {
    #[default]
    Idle,
    Capturing,
    Encoding,
    Stopping,
    Error,
}

/// Boundary for cross-platform monitor and window capture.
pub trait ScreenCaptureProvider: Send + Sync {
    /// Enumerates capturable monitors and windows.
    fn list_sources(&self) -> Result<Vec<CaptureSource>, EmumbleError>;

    /// Begins capturing frames for the given source identifier.
    fn start_capture(&self, source_id: &str) -> Result<(), EmumbleError>;

    /// Stops any active capture session.
    fn stop_capture(&self) -> Result<(), EmumbleError>;
}

/// Boundary for cross-platform system/desktop audio loopback capture.
pub trait LoopbackCaptureProvider: Send + Sync {
    /// Begins capturing desktop audio from the specified output/monitor device or default output.
    fn start_loopback(&self, device_id: Option<&str>) -> Result<(), EmumbleError>;

    /// Stops any active system audio loopback capture.
    fn stop_loopback(&self) -> Result<(), EmumbleError>;
}

/// Combined dyn-compatible media pipeline spanning screen capture, loopback audio, and encoding.
pub trait MediaPipeline: ScreenCaptureProvider + LoopbackCaptureProvider + Send + Sync {
    /// Returns the current pipeline lifecycle state.
    fn pipeline_state(&self) -> MediaPipelineState;

    /// Enumerates available desktop/system audio loopback or monitor sources.
    fn list_loopback_sources(&self) -> Result<Vec<LoopbackSourceInfo>, EmumbleError>;

    /// Returns the latest system audio loopback capture status snapshot.
    fn loopback_status(&self) -> LoopbackCaptureStatus;

    /// Applies updated loopback audio capture configuration.
    fn configure_loopback(&self, config: LoopbackAudioConfig) -> Result<(), EmumbleError>;

    /// Returns probed video encoder capabilities (empty until FFmpeg probing lands).
    fn encoder_capabilities(&self) -> Vec<EncoderCapability>;

    /// Configures the active video encoder parameters.
    fn configure_encoder(&self, config: VideoEncoderConfig) -> Result<(), EmumbleError>;

    /// Requests an immediate intra/keyframe (e.g. in response to PLI/FIR).
    fn request_keyframe(&self) -> Result<(), EmumbleError>;

    /// Returns static metadata describing the active platform media backend seam.
    fn platform_info(&self) -> MediaPlatformInfo;
}
