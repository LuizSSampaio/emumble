//! Screen/window capture, system audio loopback, and video codec boundary.
//!
//! Phase 1 provides the decoupled trait, DTO, validation, and `target_os` platform seam
//! contracts; concrete DXGI/WGC, Wayland Portal + PipeWire, X11 MIT-SHM, WASAPI loopback,
//! and FFmpeg codecs land in Phase 4 (`#8`, `#9`, `#10`).

pub mod platform;
mod stub;
#[cfg(test)]
mod tests;
pub mod traits;

pub use platform::{
    DisplayServerKind, LoopbackBackendKind, LoopbackCaptureBackend, MediaPlatformInfo,
    ScreenCaptureBackend, ScreenCaptureBackendKind, current_platform_media_info,
};
pub use stub::StubMediaPipeline;
pub use traits::{
    CaptureSource, CaptureSourceInfo, CaptureSourceKind, DEFAULT_KEYFRAME_INTERVAL_SECS,
    EncoderCapability, LOOPBACK_CHANNELS, LOOPBACK_FRAME_MS, LOOPBACK_FRAME_SAMPLES_PER_CHANNEL,
    LOOPBACK_SAMPLE_RATE_HZ, LoopbackAudioConfig, LoopbackCaptureProvider, LoopbackCaptureStatus,
    LoopbackSampleFormat, LoopbackSourceInfo, MAX_BITRATE_KBPS, MAX_FPS,
    MAX_KEYFRAME_INTERVAL_SECS, MAX_LOOPBACK_CHANNELS, MAX_LOOPBACK_FRAME_MS, MAX_LOOPBACK_GAIN,
    MAX_LOOPBACK_SAMPLE_RATE_HZ, MAX_VIDEO_DIMENSION, MIN_BITRATE_KBPS, MIN_LOOPBACK_FRAME_MS,
    MIN_LOOPBACK_GAIN, MIN_LOOPBACK_SAMPLE_RATE_HZ, MediaError, MediaPipeline, MediaPipelineState,
    PixelFormat, ResolvedVideoPreset, ScreenCaptureConfig, ScreenCaptureProvider, VideoCodecKind,
    VideoDecoderBackend, VideoEncoderBackend, VideoEncoderConfig, VideoEncoderPreset,
    VideoFrameDescriptor, VideoFrameMeta, round_down_even, validate_loopback_gain,
    validate_non_empty_id,
};
