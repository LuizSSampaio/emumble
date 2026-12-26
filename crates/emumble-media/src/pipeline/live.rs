//! [`LiveMediaPipeline`] struct, constructors, codec helpers, and shutdown lifecycle.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use emumble_core::error::EmumbleError;

use super::state::{LazyCaptureHal, LazyLoopbackHal, PipelineEncoderState};
use crate::capture::LiveScreenCapture;
use crate::codec::{FfmpegVideoDecoder, FfmpegVideoEncoder, probe_decoder_capabilities};
use crate::hal::{LoopbackHal, ScreenCaptureHal};
use crate::loopback::LiveLoopbackEngine;
use crate::traits::{
    CapturedVideoFrame, EncodedVideoPacket, LoopbackCaptureProvider, LoopbackCaptureStatus,
    MediaError, MediaPipeline, ScreenCaptureConfig, ScreenCaptureProvider, SystemAudioCapture,
    VideoCodecKind, VideoDecoderBackend, VideoEncoder, VideoEncoderConfig, VideoFrameSink,
};

/// Live media pipeline coordinating screen/window capture, 48 kHz stereo loopback audio,
/// and hardware-accelerated FFmpeg video encoding/decoding.
///
/// Construction via [`LiveMediaPipeline::new`] is 100% lazy and performs zero display-server,
/// portal, PipeWire, PulseAudio, WASAPI, DXGI, WGC, or FFmpeg initialization.
pub struct LiveMediaPipeline {
    pub(super) capture: LiveScreenCapture,
    pub(super) loopback: LiveLoopbackEngine,
    pub(super) state: PipelineEncoderState,
}

impl std::fmt::Debug for LiveMediaPipeline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LiveMediaPipeline")
            .field("pipeline_state", &self.pipeline_state())
            .field("loopback_status", &self.loopback_status())
            .finish()
    }
}

impl Default for LiveMediaPipeline {
    fn default() -> Self {
        Self::new()
    }
}

impl LiveMediaPipeline {
    /// Creates a new lazy [`LiveMediaPipeline`] backed by default platform HALs without
    /// opening any OS capture/audio devices or probing FFmpeg eagerly.
    pub fn new() -> Self {
        Self::with_hals(
            Arc::new(LazyCaptureHal::new()),
            Arc::new(LazyLoopbackHal::new()),
        )
    }

    /// Creates a [`LiveMediaPipeline`] backed by explicit [`ScreenCaptureHal`] and
    /// [`LoopbackHal`] implementations (for deterministic testing with mocks).
    pub fn with_hals(
        capture_hal: Arc<dyn ScreenCaptureHal>,
        loopback_hal: Arc<dyn LoopbackHal>,
    ) -> Self {
        Self {
            capture: LiveScreenCapture::new(capture_hal),
            loopback: LiveLoopbackEngine::new(loopback_hal),
            state: PipelineEncoderState::default(),
        }
    }

    /// Returns a reference to the underlying [`LiveScreenCapture`] engine.
    pub fn capture(&self) -> &LiveScreenCapture {
        &self.capture
    }

    /// Returns a reference to the underlying [`LiveLoopbackEngine`].
    pub fn loopback(&self) -> &LiveLoopbackEngine {
        &self.loopback
    }

    /// Returns the latest system audio loopback capture status snapshot.
    pub fn loopback_status(&self) -> LoopbackCaptureStatus {
        self.loopback.loopback_status()
    }

    /// Starts screen/window capture with an explicit [`ScreenCaptureConfig`].
    pub fn start_capture_with_config(
        &self,
        config: ScreenCaptureConfig,
    ) -> Result<(), EmumbleError> {
        self.capture.start_capture_with_config(config)
    }

    /// Sets or clears the synchronous frame sink receiving every paced frame.
    pub fn set_frame_sink(&self, sink: Option<Arc<dyn VideoFrameSink>>) {
        self.capture.set_frame_sink(sink);
    }

    /// Returns the most recently published captured frame, if any.
    pub fn latest_frame(&self) -> Option<CapturedVideoFrame> {
        self.capture.latest_frame()
    }

    /// Lazily probes and caches available FFmpeg video decoder backends.
    pub fn decoder_capabilities(&self) -> Vec<(VideoCodecKind, VideoDecoderBackend, bool)> {
        self.state
            .decoder_caps
            .get_or_init(probe_decoder_capabilities)
            .clone()
    }

    /// Returns the most recently configured [`VideoEncoderConfig`], if set.
    pub fn active_encoder_config(&self) -> Option<VideoEncoderConfig> {
        self.state
            .config
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Creates a standalone [`FfmpegVideoEncoder`] using `config`.
    pub fn create_encoder(
        &self,
        config: VideoEncoderConfig,
    ) -> Result<FfmpegVideoEncoder, EmumbleError> {
        FfmpegVideoEncoder::new(config)
    }

    /// Creates a standalone [`FfmpegVideoDecoder`] for `codec` and `preferred` backend.
    pub fn create_decoder(
        &self,
        codec: VideoCodecKind,
        preferred: VideoDecoderBackend,
    ) -> Result<FfmpegVideoDecoder, EmumbleError> {
        FfmpegVideoDecoder::new(codec, preferred)
    }

    /// Encodes `frame` using the pipeline's configured encoder (initializing it lazily).
    pub fn encode_frame(
        &self,
        frame: &CapturedVideoFrame,
    ) -> Result<Vec<EncodedVideoPacket>, EmumbleError> {
        let mut enc_guard = self.state.encoder.lock().unwrap_or_else(|e| e.into_inner());
        if enc_guard.is_none() {
            let cfg = self
                .state
                .config
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
                .ok_or_else(|| {
                    MediaError::EncoderUnavailable("video encoder is not configured".to_owned())
                })?;
            *enc_guard = Some(FfmpegVideoEncoder::new(cfg)?);
        }
        let enc = enc_guard.as_mut().expect("encoder initialized");
        if self.state.keyframe_requested.swap(false, Ordering::AcqRel) {
            enc.request_keyframe();
        }
        enc.encode(frame)
    }

    /// Flushes any delayed packets from the pipeline's active encoder, if opened.
    pub fn flush_encoder(&self) -> Result<Vec<EncodedVideoPacket>, EmumbleError> {
        let mut enc_guard = self.state.encoder.lock().unwrap_or_else(|e| e.into_inner());
        match enc_guard.as_mut() {
            Some(enc) => enc.flush(),
            None => Ok(Vec::new()),
        }
    }

    /// Stops capture, stops loopback, and tears down any active encoder instance cleanly.
    pub fn stop_all(&self) -> Result<(), EmumbleError> {
        self.state.stopping.store(true, Ordering::Release);
        let cap_res = self.capture.stop_capture();
        let lb_res = self.loopback.stop_loopback();
        *self.state.encoder.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.state.stopping.store(false, Ordering::Release);
        cap_res.and(lb_res)
    }
}

impl Drop for LiveMediaPipeline {
    fn drop(&mut self) {
        let _ = self.stop_all();
    }
}
