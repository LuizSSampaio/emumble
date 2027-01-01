//! Trait implementations for [`super::LiveMediaPipeline`].

use std::sync::Arc;
use std::sync::atomic::Ordering;

use emumble_core::error::EmumbleError;
use tokio::sync::mpsc;

use super::LiveMediaPipeline;
use crate::codec::probe_encoder_capabilities;
use crate::platform::{MediaPlatformInfo, current_platform_media_info};
use crate::traits::{
    CaptureSource, CapturedVideoFrame, EncoderCapability, LoopbackAudioConfig,
    LoopbackCaptureProvider, LoopbackCaptureStatus, LoopbackPcmSink, LoopbackSourceInfo,
    MediaPipeline, MediaPipelineState, ScreenCaptureProvider, SystemAudioCapture, ThumbnailPreview,
    VideoEncoder, VideoEncoderConfig,
};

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
            let has_encoder = self
                .state
                .encoder
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_some()
                || self
                    .state
                    .config
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .is_some();
            if has_encoder {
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
        *self.state.config.lock().unwrap_or_else(|e| e.into_inner()) = Some(config.clone());
        if let Some(enc) = self
            .state
            .encoder
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
        {
            enc.reconfigure(config)?;
        }
        Ok(())
    }

    fn request_keyframe(&self) -> Result<(), EmumbleError> {
        self.state.keyframe_requested.store(true, Ordering::Release);
        if let Some(enc) = self
            .state
            .encoder
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
        {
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
