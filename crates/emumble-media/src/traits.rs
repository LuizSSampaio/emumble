//! Screen/window capture, system audio loopback, video frame, and codec DTOs and traits.

mod capture;
mod codec;
mod encoder_config;
mod error;
mod loopback;
mod pipeline;
mod video_codec;

pub use capture::{
    CaptureSource, CaptureSourceInfo, CaptureSourceKind, CapturedVideoFrame, PixelFormat,
    ScreenCaptureConfig, ThumbnailPreview, VideoFrameDescriptor, VideoFrameMeta, VideoFrameSink,
};
pub use codec::{EncoderCapability, VideoCodecKind, VideoDecoderBackend, VideoEncoderBackend};
pub use encoder_config::{ResolvedVideoPreset, VideoEncoderConfig, VideoEncoderPreset};
pub use error::{
    DEFAULT_KEYFRAME_INTERVAL_SECS, LOOPBACK_CHANNELS, LOOPBACK_FRAME_MS,
    LOOPBACK_FRAME_SAMPLES_PER_CHANNEL, LOOPBACK_SAMPLE_RATE_HZ, MAX_BITRATE_KBPS, MAX_FPS,
    MAX_KEYFRAME_INTERVAL_SECS, MAX_LOOPBACK_CHANNELS, MAX_LOOPBACK_FRAME_MS, MAX_LOOPBACK_GAIN,
    MAX_LOOPBACK_SAMPLE_RATE_HZ, MAX_VIDEO_DIMENSION, MIN_BITRATE_KBPS, MIN_LOOPBACK_FRAME_MS,
    MIN_LOOPBACK_GAIN, MIN_LOOPBACK_SAMPLE_RATE_HZ, MediaError, round_down_even,
    validate_loopback_gain, validate_non_empty_id,
};
pub use loopback::{
    LoopbackAudioConfig, LoopbackAudioFrame, LoopbackCaptureStatus, LoopbackPcmSink,
    LoopbackSampleFormat, LoopbackSourceInfo, SystemAudioCapture,
};
pub use pipeline::{
    LoopbackCaptureProvider, MediaPipeline, MediaPipelineState, ScreenCaptureProvider,
};
pub use video_codec::{DecodedVideoFrame, EncodedVideoPacket, VideoDecoder, VideoEncoder};
