//! Screen/window capture, system audio loopback, and video codec boundary.
//!
//! Provides cross-platform trait, DTO, validation, HAL, mock, and `target_os` platform seam
//! contracts for DXGI/WGC, Wayland Portal + PipeWire, X11 MIT-SHM, WASAPI loopback,
//! PipeWire/PulseAudio monitor loopback, and FFmpeg video encoding/decoding.

pub mod capture;
pub mod codec;
pub mod hal;
pub mod loopback;
pub mod mock;
pub mod pipeline;
pub mod platform;
mod stub;
#[cfg(test)]
mod tests;
pub mod traits;

pub use capture::LiveScreenCapture;
pub use capture::preview::frame_to_preview_decoded;
pub use codec::{
    FfmpegVideoDecoder, FfmpegVideoEncoder, init_ffmpeg, probe_decoder_capabilities,
    probe_encoder_capabilities,
};
pub use hal::{
    ActiveCaptureSession, ActiveLoopbackSession, CaptureSessionEvent, LoopbackHal,
    LoopbackSessionEvent, RawLoopbackChunk, ScreenCaptureHal,
};
pub use loopback::LiveLoopbackEngine;
pub use mock::{MockLoopbackHal, MockScreenCaptureHal};
pub use pipeline::LiveMediaPipeline;
pub use platform::{
    DisplayServerKind, LoopbackBackendKind, LoopbackCaptureBackend, MediaPlatformInfo,
    ScreenCaptureBackend, ScreenCaptureBackendKind, current_platform_media_info,
};
pub use stub::StubMediaPipeline;
pub use traits::{
    CaptureSource, CaptureSourceInfo, CaptureSourceKind, CapturedVideoFrame,
    DEFAULT_KEYFRAME_INTERVAL_SECS, DecodedVideoFrame, EncodedVideoPacket, EncoderCapability,
    LOOPBACK_CHANNELS, LOOPBACK_FRAME_MS, LOOPBACK_FRAME_SAMPLES_PER_CHANNEL,
    LOOPBACK_SAMPLE_RATE_HZ, LoopbackAudioConfig, LoopbackAudioFrame, LoopbackCaptureProvider,
    LoopbackCaptureStatus, LoopbackPcmSink, LoopbackSampleFormat, LoopbackSourceInfo,
    MAX_BITRATE_KBPS, MAX_FPS, MAX_KEYFRAME_INTERVAL_SECS, MAX_LOOPBACK_CHANNELS,
    MAX_LOOPBACK_FRAME_MS, MAX_LOOPBACK_GAIN, MAX_LOOPBACK_SAMPLE_RATE_HZ, MAX_VIDEO_DIMENSION,
    MIN_BITRATE_KBPS, MIN_LOOPBACK_FRAME_MS, MIN_LOOPBACK_GAIN, MIN_LOOPBACK_SAMPLE_RATE_HZ,
    MediaError, MediaPipeline, MediaPipelineState, PixelFormat, ResolvedVideoPreset,
    ScreenCaptureConfig, ScreenCaptureProvider, SystemAudioCapture, ThumbnailPreview,
    VideoCodecKind, VideoDecoder, VideoDecoderBackend, VideoEncoder, VideoEncoderBackend,
    VideoEncoderConfig, VideoEncoderPreset, VideoFrameDescriptor, VideoFrameMeta, VideoFrameSink,
    round_down_even, validate_loopback_gain, validate_non_empty_id,
};
