//! Hardware Abstraction Layer (HAL) traits for OS screen capture and audio loopback.

use emumble_core::error::EmumbleError;
use tokio::sync::mpsc;

use crate::platform::{LoopbackBackendKind, ScreenCaptureBackendKind};
use crate::traits::{
    CaptureSourceInfo, CapturedVideoFrame, LoopbackAudioConfig, LoopbackSourceInfo,
    ScreenCaptureConfig, ThumbnailPreview,
};

/// Asynchronous lifecycle or geometry event emitted by an active screen capture session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureSessionEvent {
    Resized { width: u32, height: u32 },
    AccessLost { reason: String },
    Closed { reason: String },
    RestoreTokenUpdated { token: String },
    Error { reason: String },
}

/// Opaque handle representing a live OS or mock screen/window capture session.
///
/// Dropping this handle stops and cleans up the underlying capture session cleanly.
pub trait ActiveCaptureSession: Send {
    /// Returns the source identifier being captured.
    fn source_id(&self) -> &str;

    /// Returns the latest portal restore token when supported (e.g. Wayland ScreenCast).
    fn restore_token(&self) -> Option<String> {
        None
    }
}

/// Cross-platform HAL for monitor and application window capture.
pub trait ScreenCaptureHal: Send + Sync {
    /// Returns the capture backend technology provided by this HAL.
    fn backend_kind(&self) -> ScreenCaptureBackendKind;

    /// Enumerates capturable monitors and application windows.
    fn enumerate_sources(&self) -> Result<Vec<CaptureSourceInfo>, EmumbleError>;

    /// Grabs a single `RGBA8` thumbnail preview for `source_id` without continuous streaming.
    fn grab_thumbnail(&self, source_id: &str) -> Result<Option<ThumbnailPreview>, EmumbleError>;

    /// Starts an active capture session pushing frames to `frame_tx` and events to `event_tx`.
    fn start_session(
        &self,
        config: &ScreenCaptureConfig,
        frame_tx: mpsc::Sender<CapturedVideoFrame>,
        event_tx: mpsc::Sender<CaptureSessionEvent>,
    ) -> Result<Box<dyn ActiveCaptureSession>, EmumbleError>;
}

/// Raw native-rate audio chunk produced by an OS or mock loopback capture backend.
#[derive(Debug, Clone, PartialEq)]
pub struct RawLoopbackChunk {
    pub samples_interleaved: Vec<f32>,
    pub sample_rate_hz: u32,
    pub channels: u16,
    pub is_silent: bool,
}

/// Asynchronous device or format event emitted by an active loopback audio session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoopbackSessionEvent {
    DefaultDeviceChanged {
        device_id: String,
        sample_rate_hz: u32,
        channels: u16,
    },
    DeviceInvalidated {
        reason: String,
    },
    FormatChanged {
        sample_rate_hz: u32,
        channels: u16,
    },
    Error {
        reason: String,
    },
}

/// Opaque handle representing a live OS or mock system audio loopback session.
///
/// Dropping this handle stops and cleans up the underlying loopback capture stream cleanly.
pub trait ActiveLoopbackSession: Send {
    /// Returns the resolved device identifier being captured.
    fn device_id(&self) -> &str;

    /// Returns the native capture sample rate in Hz.
    fn sample_rate_hz(&self) -> u32;

    /// Returns the native capture channel count.
    fn channels(&self) -> u16;
}

/// Cross-platform HAL for desktop/system audio loopback capture.
pub trait LoopbackHal: Send + Sync {
    /// Returns the loopback backend technology provided by this HAL.
    fn backend_kind(&self) -> LoopbackBackendKind;

    /// Enumerates available desktop/system audio loopback or monitor sources.
    fn enumerate_sources(&self) -> Result<Vec<LoopbackSourceInfo>, EmumbleError>;

    /// Starts an active loopback session pushing raw chunks to `raw_tx` and events to `event_tx`.
    fn start_session(
        &self,
        config: &LoopbackAudioConfig,
        raw_tx: mpsc::Sender<RawLoopbackChunk>,
        event_tx: mpsc::Sender<LoopbackSessionEvent>,
    ) -> Result<Box<dyn ActiveLoopbackSession>, EmumbleError>;
}
