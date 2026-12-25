//! Video codec kinds, hardware/software backend enums, and encoder capability DTOs.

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
