//! [`ScreenCaptureHal`] implementation for [`MockScreenCaptureHal`].

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use emumble_core::error::EmumbleError;
use tokio::sync::mpsc;

use super::super::state::{ActiveCaptureSlot, CaptureMockState};
use super::super::{MockScreenCaptureHal, mark_closed};
use crate::hal::{ActiveCaptureSession, CaptureSessionEvent, ScreenCaptureHal};
use crate::platform::ScreenCaptureBackendKind;
use crate::traits::{
    CaptureSourceInfo, CapturedVideoFrame, MediaError, ScreenCaptureConfig, ThumbnailPreview,
    validate_non_empty_id,
};

struct MockCaptureSession {
    source_id: String,
    restore_token: Option<String>,
    closed: Arc<AtomicBool>,
    state: Arc<Mutex<CaptureMockState>>,
}

impl ActiveCaptureSession for MockCaptureSession {
    fn source_id(&self) -> &str {
        &self.source_id
    }

    fn restore_token(&self) -> Option<String> {
        self.restore_token.clone()
    }
}

impl Drop for MockCaptureSession {
    fn drop(&mut self) {
        mark_closed(&self.closed);
        if let Ok(mut guard) = self.state.lock()
            && guard
                .active
                .as_ref()
                .is_some_and(|a| Arc::ptr_eq(&a.closed, &self.closed))
        {
            guard.active = None;
        }
    }
}

impl ScreenCaptureHal for MockScreenCaptureHal {
    fn backend_kind(&self) -> ScreenCaptureBackendKind {
        self.inner.lock().expect("mock capture lock").backend_kind
    }

    fn enumerate_sources(&self) -> Result<Vec<CaptureSourceInfo>, EmumbleError> {
        Ok(self
            .inner
            .lock()
            .expect("mock capture lock")
            .sources
            .clone())
    }

    fn grab_thumbnail(&self, source_id: &str) -> Result<Option<ThumbnailPreview>, EmumbleError> {
        validate_non_empty_id("source_id", source_id)?;
        let guard = self.inner.lock().expect("mock capture lock");
        let Some(source) = guard.sources.iter().find(|s| s.id == source_id) else {
            return Err(MediaError::SourceNotFound(source_id.to_owned()).into());
        };
        if let Some(existing) = guard.thumbnails.get(source_id) {
            return Ok(Some(existing.clone()));
        }
        let width = source.width.clamp(2, 64);
        let height = source.height.clamp(2, 36);
        let rgba8: Arc<[u8]> = Arc::from(vec![0x80u8; (width * height * 4) as usize]);
        Ok(Some(ThumbnailPreview::new(width, height, rgba8)?))
    }

    fn start_session(
        &self,
        config: &ScreenCaptureConfig,
        frame_tx: mpsc::Sender<CapturedVideoFrame>,
        event_tx: mpsc::Sender<CaptureSessionEvent>,
    ) -> Result<Box<dyn ActiveCaptureSession>, EmumbleError> {
        config.validate()?;
        let mut guard = self.inner.lock().expect("mock capture lock");
        if guard.fail_next_starts > 0 {
            guard.fail_next_starts -= 1;
            return Err(MediaError::BackendUnavailable(
                "mock screen capture start failure".to_owned(),
            )
            .into());
        }
        if !guard.sources.iter().any(|s| s.id == config.source_id) {
            return Err(MediaError::SourceNotFound(config.source_id.clone()).into());
        }
        guard.start_count += 1;
        guard.last_config = Some(config.clone());
        let closed = Arc::new(AtomicBool::new(false));
        let restore_token = guard
            .restore_token
            .clone()
            .or_else(|| config.persist_token.clone());
        guard.active = Some(ActiveCaptureSlot {
            source_id: config.source_id.clone(),
            frame_tx: frame_tx.clone(),
            event_tx: event_tx.clone(),
            closed: Arc::clone(&closed),
        });
        while let Some(frame) = guard.pending_frames.pop_front() {
            if frame_tx.try_send(frame).is_err() {
                break;
            }
        }
        if let Some(token) = restore_token.clone() {
            let _ = event_tx.try_send(CaptureSessionEvent::RestoreTokenUpdated { token });
        }
        Ok(Box::new(MockCaptureSession {
            source_id: config.source_id.clone(),
            restore_token,
            closed,
            state: Arc::clone(&self.inner),
        }))
    }
}
