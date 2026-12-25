//! Video encoder quality presets and validated WebRTC encoder configuration.

use super::codec::{VideoCodecKind, VideoEncoderBackend};
use super::error::{
    DEFAULT_KEYFRAME_INTERVAL_SECS, MAX_BITRATE_KBPS, MAX_FPS, MAX_KEYFRAME_INTERVAL_SECS,
    MAX_VIDEO_DIMENSION, MIN_BITRATE_KBPS, MediaError,
};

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
