//! Screen capture source metadata, capture config, pixel formats, and video frame metadata.

use std::sync::Arc;

use super::{MAX_FPS, MAX_VIDEO_DIMENSION, MediaError, validate_non_empty_id};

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

/// Captured video frame payload paired with validated metadata and source origin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedVideoFrame {
    pub meta: VideoFrameMeta,
    pub data: Arc<[u8]>,
    pub cursor_included: bool,
    pub source_id: String,
}

impl CapturedVideoFrame {
    /// Validates frame metadata and verifies `data.len()` covers the required plane bytes.
    pub fn validate(&self) -> Result<(), MediaError> {
        let required = self.meta.required_buffer_bytes()?;
        if self.data.len() < required {
            return Err(MediaError::InvalidFrame(format!(
                "frame buffer length {} is smaller than required {required} bytes",
                self.data.len()
            )));
        }
        Ok(())
    }

    /// Constructs and validates a captured video frame.
    pub fn new(
        meta: VideoFrameMeta,
        data: Arc<[u8]>,
        cursor_included: bool,
        source_id: impl Into<String>,
    ) -> Result<Self, MediaError> {
        let source_id = source_id.into();
        validate_non_empty_id("source_id", &source_id)?;
        let frame = Self {
            meta,
            data,
            cursor_included,
            source_id,
        };
        frame.validate()?;
        Ok(frame)
    }
}

/// Tightly packed `RGBA8` thumbnail image suitable for UI source picker previews.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThumbnailPreview {
    pub width: u32,
    pub height: u32,
    pub rgba8: Arc<[u8]>,
}

impl ThumbnailPreview {
    /// Constructs and validates a tightly packed `RGBA8` thumbnail preview.
    pub fn new(width: u32, height: u32, rgba8: Arc<[u8]>) -> Result<Self, MediaError> {
        let stride = PixelFormat::Rgba8.min_row_stride(width)?;
        let expected = PixelFormat::Rgba8.required_buffer_bytes(width, height, stride)?;
        if rgba8.len() != expected {
            return Err(MediaError::InvalidFrame(format!(
                "thumbnail rgba8 length {} does not match expected {expected} bytes for {width}x{height}",
                rgba8.len()
            )));
        }
        Ok(Self {
            width,
            height,
            rgba8,
        })
    }
}

/// Callback sink receiving captured video frames from a capture engine or pipeline.
pub trait VideoFrameSink: Send + Sync {
    /// Handles a newly captured video frame.
    fn on_frame(&self, frame: CapturedVideoFrame);
}
