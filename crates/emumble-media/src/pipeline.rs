//! Live media pipeline coordinator combining screen capture, loopback, and video encoding.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use emumble_core::error::EmumbleError;
use emumble_core::lock_unpoisoned;
use tokio::sync::mpsc;

use crate::capture::LiveScreenCapture;
use crate::codec::{
    FfmpegVideoDecoder, FfmpegVideoEncoder, probe_decoder_capabilities, probe_encoder_capabilities,
};
use crate::hal::{
    ActiveCaptureSession, ActiveLoopbackSession, CaptureSessionEvent, LoopbackHal,
    LoopbackSessionEvent, RawLoopbackChunk, ScreenCaptureHal,
};
use crate::loopback::LiveLoopbackEngine;
use crate::platform::{
    LoopbackBackendKind, MediaPlatformInfo, ScreenCaptureBackendKind, current_platform_media_info,
    default_loopback_hal, default_screen_capture_hal,
};
use crate::traits::{
    CaptureSource, CaptureSourceInfo, CapturedVideoFrame, EncodedVideoPacket, EncoderCapability,
    LoopbackAudioConfig, LoopbackCaptureProvider, LoopbackCaptureStatus, LoopbackPcmSink,
    LoopbackSourceInfo, MediaError, MediaPipeline, MediaPipelineState, ScreenCaptureConfig,
    ScreenCaptureProvider, SystemAudioCapture, ThumbnailPreview, VideoCodecKind,
    VideoDecoderBackend, VideoEncoder, VideoEncoderConfig, VideoFrameSink,
};

#[derive(Default)]
struct LazyCaptureHal {
    inner: OnceLock<Arc<dyn ScreenCaptureHal>>,
}

impl LazyCaptureHal {
    fn get(&self) -> &Arc<dyn ScreenCaptureHal> {
        self.inner.get_or_init(default_screen_capture_hal)
    }
}

impl ScreenCaptureHal for LazyCaptureHal {
    fn backend_kind(&self) -> ScreenCaptureBackendKind {
        self.get().backend_kind()
    }

    fn enumerate_sources(&self) -> Result<Vec<CaptureSourceInfo>, EmumbleError> {
        self.get().enumerate_sources()
    }

    fn grab_thumbnail(&self, source_id: &str) -> Result<Option<ThumbnailPreview>, EmumbleError> {
        self.get().grab_thumbnail(source_id)
    }

    fn start_session(
        &self,
        config: &ScreenCaptureConfig,
        frame_tx: mpsc::Sender<CapturedVideoFrame>,
        event_tx: mpsc::Sender<CaptureSessionEvent>,
    ) -> Result<Box<dyn ActiveCaptureSession>, EmumbleError> {
        self.get().start_session(config, frame_tx, event_tx)
    }
}

#[derive(Default)]
struct LazyLoopbackHal {
    inner: OnceLock<Arc<dyn LoopbackHal>>,
}

impl LazyLoopbackHal {
    fn get(&self) -> &Arc<dyn LoopbackHal> {
        self.inner.get_or_init(default_loopback_hal)
    }
}

impl LoopbackHal for LazyLoopbackHal {
    fn backend_kind(&self) -> LoopbackBackendKind {
        self.get().backend_kind()
    }

    fn enumerate_sources(&self) -> Result<Vec<LoopbackSourceInfo>, EmumbleError> {
        self.get().enumerate_sources()
    }

    fn start_session(
        &self,
        config: &LoopbackAudioConfig,
        raw_tx: mpsc::Sender<RawLoopbackChunk>,
        event_tx: mpsc::Sender<LoopbackSessionEvent>,
    ) -> Result<Box<dyn ActiveLoopbackSession>, EmumbleError> {
        self.get().start_session(config, raw_tx, event_tx)
    }
}

#[derive(Default)]
struct EncoderSlot {
    config: Option<VideoEncoderConfig>,
    encoder: Option<FfmpegVideoEncoder>,
}

#[derive(Default)]
struct PipelineEncoderState {
    encoder_caps: OnceLock<Vec<EncoderCapability>>,
    decoder_caps: OnceLock<Vec<(VideoCodecKind, VideoDecoderBackend, bool)>>,
    slot: Mutex<EncoderSlot>,
    keyframe_requested: AtomicBool,
    stopping: AtomicBool,
}

/// Live media pipeline coordinating screen/window capture, 48 kHz stereo loopback audio,
/// and hardware-accelerated FFmpeg video encoding/decoding.
///
/// Construction via [`LiveMediaPipeline::new`] is 100% lazy and performs zero display-server,
/// portal, PipeWire, PulseAudio, WASAPI, DXGI, WGC, or FFmpeg initialization.
pub struct LiveMediaPipeline {
    capture: LiveScreenCapture,
    loopback: LiveLoopbackEngine,
    state: PipelineEncoderState,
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
            Arc::new(LazyCaptureHal::default()),
            Arc::new(LazyLoopbackHal::default()),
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
        lock_unpoisoned(&self.state.slot).config.clone()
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
        let mut slot = lock_unpoisoned(&self.state.slot);
        if slot.encoder.is_none() {
            let cfg = slot.config.clone().ok_or_else(|| {
                MediaError::EncoderUnavailable("video encoder is not configured".to_owned())
            })?;
            slot.encoder = Some(FfmpegVideoEncoder::new(cfg)?);
        }
        let enc = slot.encoder.as_mut().expect("encoder initialized");
        if self.state.keyframe_requested.swap(false, Ordering::AcqRel) {
            enc.request_keyframe();
        }
        enc.encode(frame)
    }

    /// Flushes any delayed packets from the pipeline's active encoder, if opened.
    pub fn flush_encoder(&self) -> Result<Vec<EncodedVideoPacket>, EmumbleError> {
        let mut slot = lock_unpoisoned(&self.state.slot);
        match slot.encoder.as_mut() {
            Some(enc) => enc.flush(),
            None => Ok(Vec::new()),
        }
    }

    /// Stops capture, stops loopback, and tears down any active encoder instance cleanly.
    pub fn stop_all(&self) -> Result<(), EmumbleError> {
        self.state.stopping.store(true, Ordering::Release);
        let cap_res = self.capture.stop_capture();
        let lb_res = self.loopback.stop_loopback();
        lock_unpoisoned(&self.state.slot).encoder = None;
        self.state.stopping.store(false, Ordering::Release);
        cap_res.and(lb_res)
    }
}

impl Drop for LiveMediaPipeline {
    fn drop(&mut self) {
        let _ = self.stop_all();
    }
}

impl ScreenCaptureProvider for LiveMediaPipeline {
    fn list_sources(&self) -> Result<Vec<CaptureSource>, EmumbleError> {
        self.capture.list_sources()
    }

    fn start_capture(&self, source_id: &str) -> Result<(), EmumbleError> {
        self.capture.start_capture(source_id)
    }

    fn stop_capture(&self) -> Result<(), EmumbleError> {
        self.state.stopping.store(true, Ordering::Release);
        let res = self.capture.stop_capture();
        self.state.stopping.store(false, Ordering::Release);
        res
    }
}

impl LoopbackCaptureProvider for LiveMediaPipeline {
    fn start_loopback(&self, device_id: Option<&str>) -> Result<(), EmumbleError> {
        self.loopback.start_loopback(device_id)
    }

    fn stop_loopback(&self) -> Result<(), EmumbleError> {
        self.loopback.stop_loopback()
    }
}

impl MediaPipeline for LiveMediaPipeline {
    fn pipeline_state(&self) -> MediaPipelineState {
        if self.state.stopping.load(Ordering::Acquire) {
            return MediaPipelineState::Stopping;
        }
        let status = self.capture.status();
        if status.capturing {
            let slot = lock_unpoisoned(&self.state.slot);
            if slot.encoder.is_some() || slot.config.is_some() {
                MediaPipelineState::Encoding
            } else {
                MediaPipelineState::Capturing
            }
        } else if status.last_error.is_some() {
            MediaPipelineState::Error
        } else {
            MediaPipelineState::Idle
        }
    }

    fn list_loopback_sources(&self) -> Result<Vec<LoopbackSourceInfo>, EmumbleError> {
        self.loopback.list_loopback_sources()
    }

    fn loopback_status(&self) -> LoopbackCaptureStatus {
        self.loopback.loopback_status()
    }

    fn configure_loopback(&self, config: LoopbackAudioConfig) -> Result<(), EmumbleError> {
        self.loopback.configure_loopback(config)
    }

    fn encoder_capabilities(&self) -> Vec<EncoderCapability> {
        self.state
            .encoder_caps
            .get_or_init(probe_encoder_capabilities)
            .clone()
    }

    fn configure_encoder(&self, config: VideoEncoderConfig) -> Result<(), EmumbleError> {
        config.validate()?;
        let mut slot = lock_unpoisoned(&self.state.slot);
        slot.config = Some(config.clone());
        if let Some(enc) = slot.encoder.as_mut() {
            enc.reconfigure(config)?;
        }
        Ok(())
    }

    fn request_keyframe(&self) -> Result<(), EmumbleError> {
        self.state.keyframe_requested.store(true, Ordering::Release);
        let mut slot = lock_unpoisoned(&self.state.slot);
        if let Some(enc) = slot.encoder.as_mut() {
            self.state
                .keyframe_requested
                .store(false, Ordering::Release);
            enc.request_keyframe();
        }
        Ok(())
    }

    fn platform_info(&self) -> MediaPlatformInfo {
        current_platform_media_info()
    }

    fn has_native_display_selector(&self) -> bool {
        self.capture.has_native_display_selector()
    }

    fn grab_thumbnail(&self, source_id: &str) -> Result<Option<ThumbnailPreview>, EmumbleError> {
        self.capture.grab_thumbnail(source_id)
    }

    fn subscribe_frames(&self) -> Option<mpsc::Receiver<CapturedVideoFrame>> {
        self.capture.subscribe_frames()
    }
}

impl SystemAudioCapture for LiveMediaPipeline {
    fn configure_loopback(&self, config: LoopbackAudioConfig) -> Result<(), EmumbleError> {
        self.loopback.configure_loopback(config)
    }

    fn list_loopback_sources(&self) -> Result<Vec<LoopbackSourceInfo>, EmumbleError> {
        self.loopback.list_loopback_sources()
    }

    fn loopback_status(&self) -> LoopbackCaptureStatus {
        self.loopback.loopback_status()
    }

    fn set_gain(&self, gain: f32) -> Result<(), EmumbleError> {
        self.loopback.set_gain(gain)
    }

    fn set_muted(&self, muted: bool) {
        self.loopback.set_muted(muted);
    }

    fn pull_48khz_stereo(&self, out: &mut [f32]) -> usize {
        self.loopback.pull_48khz_stereo(out)
    }

    fn set_pcm_sink(&self, sink: Option<Arc<dyn LoopbackPcmSink>>) {
        self.loopback.set_pcm_sink(sink);
    }
}
