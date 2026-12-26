//! Lazy platform HAL wrappers and encoder state for [`super::LiveMediaPipeline`].

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, OnceLock};

use emumble_core::error::EmumbleError;
use tokio::sync::mpsc;

use crate::codec::FfmpegVideoEncoder;
use crate::hal::{
    ActiveCaptureSession, ActiveLoopbackSession, CaptureSessionEvent, LoopbackHal,
    LoopbackSessionEvent, RawLoopbackChunk, ScreenCaptureHal,
};
use crate::platform::{LoopbackBackendKind, ScreenCaptureBackendKind};
use crate::traits::{
    CaptureSourceInfo, CapturedVideoFrame, EncoderCapability, LoopbackAudioConfig,
    LoopbackSourceInfo, ScreenCaptureConfig, ThumbnailPreview, VideoCodecKind, VideoDecoderBackend,
    VideoEncoderConfig,
};

/// Resolves the platform default [`ScreenCaptureHal`] lazily on first access.
#[derive(Default)]
pub(super) struct LazyCaptureHal {
    inner: OnceLock<Arc<dyn ScreenCaptureHal>>,
}

impl LazyCaptureHal {
    pub(super) fn new() -> Self {
        Self {
            inner: OnceLock::new(),
        }
    }

    fn get(&self) -> &Arc<dyn ScreenCaptureHal> {
        self.inner.get_or_init(platform_default_capture_hal)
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

/// Resolves the platform default [`LoopbackHal`] lazily on first access.
#[derive(Default)]
pub(super) struct LazyLoopbackHal {
    inner: OnceLock<Arc<dyn LoopbackHal>>,
}

impl LazyLoopbackHal {
    pub(super) fn new() -> Self {
        Self {
            inner: OnceLock::new(),
        }
    }

    fn get(&self) -> &Arc<dyn LoopbackHal> {
        self.inner.get_or_init(platform_default_loopback_hal)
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
pub(super) struct PipelineEncoderState {
    pub(super) encoder_caps: OnceLock<Vec<EncoderCapability>>,
    pub(super) decoder_caps: OnceLock<Vec<(VideoCodecKind, VideoDecoderBackend, bool)>>,
    pub(super) config: Mutex<Option<VideoEncoderConfig>>,
    pub(super) encoder: Mutex<Option<FfmpegVideoEncoder>>,
    pub(super) keyframe_requested: AtomicBool,
    pub(super) stopping: AtomicBool,
}

fn platform_default_capture_hal() -> Arc<dyn ScreenCaptureHal> {
    #[cfg(target_os = "linux")]
    {
        crate::platform::linux::default_screen_capture_hal()
    }
    #[cfg(target_os = "windows")]
    {
        crate::platform::windows::default_screen_capture_hal()
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        Arc::new(non_desktop_unsupported::UnsupportedCaptureHal)
    }
}

fn platform_default_loopback_hal() -> Arc<dyn LoopbackHal> {
    #[cfg(target_os = "linux")]
    {
        crate::platform::linux::default_loopback_hal()
    }
    #[cfg(target_os = "windows")]
    {
        crate::platform::windows::default_loopback_hal()
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        Arc::new(non_desktop_unsupported::UnsupportedLoopbackHal)
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
mod non_desktop_unsupported {
    use emumble_core::error::EmumbleError;
    use tokio::sync::mpsc;

    use crate::hal::{
        ActiveCaptureSession, ActiveLoopbackSession, CaptureSessionEvent, LoopbackHal,
        LoopbackSessionEvent, RawLoopbackChunk, ScreenCaptureHal,
    };
    use crate::platform::{LoopbackBackendKind, ScreenCaptureBackendKind};
    use crate::traits::{
        CaptureSourceInfo, CapturedVideoFrame, LoopbackAudioConfig, LoopbackSourceInfo, MediaError,
        ScreenCaptureConfig, ThumbnailPreview, validate_non_empty_id,
    };

    pub(super) struct UnsupportedCaptureHal;

    impl ScreenCaptureHal for UnsupportedCaptureHal {
        fn backend_kind(&self) -> ScreenCaptureBackendKind {
            ScreenCaptureBackendKind::Unsupported
        }

        fn enumerate_sources(&self) -> Result<Vec<CaptureSourceInfo>, EmumbleError> {
            Err(MediaError::BackendUnavailable("unsupported platform".to_owned()).into())
        }

        fn grab_thumbnail(
            &self,
            source_id: &str,
        ) -> Result<Option<ThumbnailPreview>, EmumbleError> {
            validate_non_empty_id("source_id", source_id)?;
            Err(MediaError::BackendUnavailable("unsupported platform".to_owned()).into())
        }

        fn start_session(
            &self,
            config: &ScreenCaptureConfig,
            _frame_tx: mpsc::Sender<CapturedVideoFrame>,
            _event_tx: mpsc::Sender<CaptureSessionEvent>,
        ) -> Result<Box<dyn ActiveCaptureSession>, EmumbleError> {
            config.validate()?;
            Err(MediaError::BackendUnavailable("unsupported platform".to_owned()).into())
        }
    }

    pub(super) struct UnsupportedLoopbackHal;

    impl LoopbackHal for UnsupportedLoopbackHal {
        fn backend_kind(&self) -> LoopbackBackendKind {
            LoopbackBackendKind::Unsupported
        }

        fn enumerate_sources(&self) -> Result<Vec<LoopbackSourceInfo>, EmumbleError> {
            Err(MediaError::BackendUnavailable("unsupported platform".to_owned()).into())
        }

        fn start_session(
            &self,
            config: &LoopbackAudioConfig,
            _raw_tx: mpsc::Sender<RawLoopbackChunk>,
            _event_tx: mpsc::Sender<LoopbackSessionEvent>,
        ) -> Result<Box<dyn ActiveLoopbackSession>, EmumbleError> {
            config.validate()?;
            Err(MediaError::BackendUnavailable("unsupported platform".to_owned()).into())
        }
    }
}
