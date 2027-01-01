//! [`MockScreenCaptureHal`] builder and control methods.

mod hal_impl;

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use super::MockScreenCaptureHal;
use super::state::CaptureMockState;
use crate::hal::CaptureSessionEvent;
use crate::platform::ScreenCaptureBackendKind;
use crate::traits::{
    CaptureSourceInfo, CaptureSourceKind, CapturedVideoFrame, MediaError, PixelFormat,
    ScreenCaptureConfig, ThumbnailPreview, VideoFrameMeta,
};

impl MockScreenCaptureHal {
    /// Creates a mock screen capture HAL with a default 1920x1080 monitor and 1280x720 window.
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(CaptureMockState::with_default_sources())),
        }
    }

    /// Creates a mock screen capture HAL with zero sources.
    pub fn empty() -> Self {
        let mut state = CaptureMockState::with_default_sources();
        state.sources.clear();
        Self {
            inner: Arc::new(Mutex::new(state)),
        }
    }

    /// Creates a mock simulating Wayland `xdg-desktop-portal` with a native display selector.
    pub fn wayland_portal() -> Self {
        let mut state = CaptureMockState::with_default_sources();
        state.backend_kind = ScreenCaptureBackendKind::WaylandPortalPipeWire;
        state.sources = vec![CaptureSourceInfo {
            id: "wayland-portal".to_owned(),
            title: "Wayland Screen / Window Picker (Portal)".to_owned(),
            kind: CaptureSourceKind::Monitor,
            width: 1920,
            height: 1080,
        }];
        Self {
            inner: Arc::new(Mutex::new(state)),
        }
    }

    /// Overrides the reported [`ScreenCaptureBackendKind`] for this mock HAL.
    pub fn set_backend_kind(&self, kind: ScreenCaptureBackendKind) {
        self.inner.lock().expect("mock capture lock").backend_kind = kind;
    }

    /// Adds or replaces a capture source in the mock catalog.
    pub fn add_source(&self, source: CaptureSourceInfo) {
        let mut guard = self.inner.lock().expect("mock capture lock");
        guard.sources.retain(|s| s.id != source.id);
        guard.sources.push(source);
    }

    /// Removes a capture source by identifier.
    pub fn remove_source(&self, source_id: &str) -> bool {
        let mut guard = self.inner.lock().expect("mock capture lock");
        let before = guard.sources.len();
        guard.sources.retain(|s| s.id != source_id);
        guard.thumbnails.remove(source_id);
        guard.sources.len() < before
    }

    /// Sets an explicit thumbnail returned by `grab_thumbnail` for `source_id`.
    pub fn set_thumbnail(&self, source_id: impl Into<String>, preview: ThumbnailPreview) {
        self.inner
            .lock()
            .expect("mock capture lock")
            .thumbnails
            .insert(source_id.into(), preview);
    }

    /// Pushes a prebuilt frame to the active session, or queues it for the next session.
    pub fn push_frame(&self, frame: CapturedVideoFrame) -> bool {
        let mut guard = self.inner.lock().expect("mock capture lock");
        if let Some(session) = &guard.active
            && !session.closed.load(Ordering::Acquire)
        {
            return session.frame_tx.try_send(frame).is_ok();
        }
        guard.pending_frames.push_back(frame);
        true
    }

    /// Synthesizes and pushes a solid `BGRA8` frame for `source_id`.
    pub fn push_solid_bgra_frame(
        &self,
        source_id: &str,
        width: u32,
        height: u32,
        bgra: [u8; 4],
        pts_us: u64,
    ) -> Result<bool, MediaError> {
        let stride = PixelFormat::Bgra8.min_row_stride(width)?;
        let bytes = PixelFormat::Bgra8.required_buffer_bytes(width, height, stride)?;
        let mut buf = vec![0u8; bytes];
        for px in buf.as_chunks_mut::<4>().0 {
            *px = bgra;
        }
        let meta = VideoFrameMeta::new(width, height, stride, PixelFormat::Bgra8, pts_us)?;
        let frame = CapturedVideoFrame::new(meta, Arc::from(buf), true, source_id)?;
        Ok(self.push_frame(frame))
    }

    /// Emits a resize event and updates source metadata dimensions in the catalog.
    pub fn simulate_resize(&self, source_id: &str, width: u32, height: u32) -> bool {
        let mut guard = self.inner.lock().expect("mock capture lock");
        if let Some(src) = guard.sources.iter_mut().find(|s| s.id == source_id) {
            src.width = width;
            src.height = height;
        }
        if let Some(session) = &guard.active {
            session
                .event_tx
                .try_send(CaptureSessionEvent::Resized { width, height })
                .is_ok()
        } else {
            false
        }
    }

    /// Emits an access-lost event on any active capture session.
    pub fn simulate_access_lost(&self, reason: impl Into<String>) -> bool {
        let guard = self.inner.lock().expect("mock capture lock");
        guard.active.as_ref().is_some_and(|session| {
            session
                .event_tx
                .try_send(CaptureSessionEvent::AccessLost {
                    reason: reason.into(),
                })
                .is_ok()
        })
    }

    /// Emits a portal/window closed event and marks the active session closed.
    pub fn simulate_portal_closed(&self, reason: impl Into<String>) -> bool {
        let guard = self.inner.lock().expect("mock capture lock");
        if let Some(session) = &guard.active {
            session.closed.store(true, Ordering::Release);
            session
                .event_tx
                .try_send(CaptureSessionEvent::Closed {
                    reason: reason.into(),
                })
                .is_ok()
        } else {
            false
        }
    }

    /// Causes the next `count` `start_session` calls to fail with `BackendUnavailable`.
    pub fn set_fail_next_start(&self, count: usize) {
        self.inner
            .lock()
            .expect("mock capture lock")
            .fail_next_starts = count;
    }

    /// Sets the restore token returned for started sessions.
    pub fn set_restore_token(&self, token: Option<String>) {
        self.inner.lock().expect("mock capture lock").restore_token = token;
    }

    /// Returns the number of successful `start_session` calls.
    pub fn start_count(&self) -> usize {
        self.inner.lock().expect("mock capture lock").start_count
    }

    /// Returns the active session's `source_id`, if any.
    pub fn active_source_id(&self) -> Option<String> {
        self.inner
            .lock()
            .expect("mock capture lock")
            .active
            .as_ref()
            .filter(|s| !s.closed.load(Ordering::Acquire))
            .map(|s| s.source_id.clone())
    }

    /// Returns the configuration passed to the most recent `start_session`.
    pub fn last_config(&self) -> Option<ScreenCaptureConfig> {
        self.inner
            .lock()
            .expect("mock capture lock")
            .last_config
            .clone()
    }
}
