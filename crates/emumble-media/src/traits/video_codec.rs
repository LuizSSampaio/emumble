//! Video encoder/decoder trait boundaries and packet/frame payload DTOs.

use std::sync::Arc;

use bytes::Bytes;
use emumble_core::error::EmumbleError;

use super::capture::{CapturedVideoFrame, PixelFormat};
use super::codec::{VideoCodecKind, VideoDecoderBackend, VideoEncoderBackend};
use super::encoder_config::VideoEncoderConfig;
use super::error::MediaError;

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
