//! Deterministic in-memory [`ScreenCaptureHal`] for headless tests.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use emumble_core::error::EmumbleError;
use emumble_core::lock_unpoisoned;
use tokio::sync::mpsc;

use crate::hal::{ActiveCaptureSession, CaptureSessionEvent, ScreenCaptureHal};
use crate::platform::ScreenCaptureBackendKind;
use crate::traits::{
    CaptureSourceInfo, CaptureSourceKind, CapturedVideoFrame, MediaError, PixelFormat,
    ScreenCaptureConfig, ThumbnailPreview, VideoFrameMeta, validate_non_empty_id,
};

#[derive(Debug)]
struct ActiveCaptureSlot {
    source_id: String,
    frame_tx: mpsc::Sender<CapturedVideoFrame>,
    event_tx: mpsc::Sender<CaptureSessionEvent>,
    closed: Arc<AtomicBool>,
}

#[derive(Debug)]
struct CaptureMockState {
    backend_kind: ScreenCaptureBackendKind,
    sources: Vec<CaptureSourceInfo>,
    thumbnails: HashMap<String, ThumbnailPreview>,
    pending_frames: VecDeque<CapturedVideoFrame>,
    active: Option<ActiveCaptureSlot>,
    fail_next_starts: usize,
    start_count: usize,
    restore_token: Option<String>,
    last_config: Option<ScreenCaptureConfig>,
}

impl CaptureMockState {
    fn with_default_sources() -> Self {
        Self {
            backend_kind: ScreenCaptureBackendKind::X11MitShm,
            sources: vec![
                CaptureSourceInfo {
                    id: "mock-monitor-0".to_owned(),
                    title: "Mock Primary Monitor".to_owned(),
                    kind: CaptureSourceKind::Monitor,
                    width: 1920,
                    height: 1080,
                },
                CaptureSourceInfo {
                    id: "mock-window-1".to_owned(),
                    title: "Mock Terminal Window".to_owned(),
                    kind: CaptureSourceKind::Window,
                    width: 1280,
                    height: 720,
                },
            ],
            thumbnails: HashMap::new(),
            pending_frames: VecDeque::new(),
            active: None,
            fail_next_starts: 0,
            start_count: 0,
            restore_token: None,
            last_config: None,
        }
    }
}

/// Deterministic in-memory [`ScreenCaptureHal`] for headless tests.
#[derive(Debug, Clone)]
pub struct MockScreenCaptureHal {
    inner: Arc<Mutex<CaptureMockState>>,
}

impl Default for MockScreenCaptureHal {
    fn default() -> Self {
        Self::new()
    }
}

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
        lock_unpoisoned(&self.inner).backend_kind = kind;
    }

    /// Adds or replaces a capture source in the mock catalog.
    pub fn add_source(&self, source: CaptureSourceInfo) {
        let mut guard = lock_unpoisoned(&self.inner);
        guard.sources.retain(|s| s.id != source.id);
        guard.sources.push(source);
    }

    /// Removes a capture source by identifier.
    pub fn remove_source(&self, source_id: &str) -> bool {
        let mut guard = lock_unpoisoned(&self.inner);
        let before = guard.sources.len();
        guard.sources.retain(|s| s.id != source_id);
        guard.thumbnails.remove(source_id);
        guard.sources.len() < before
    }

    /// Sets an explicit thumbnail returned by `grab_thumbnail` for `source_id`.
    pub fn set_thumbnail(&self, source_id: impl Into<String>, preview: ThumbnailPreview) {
        lock_unpoisoned(&self.inner)
            .thumbnails
            .insert(source_id.into(), preview);
    }

    /// Pushes a prebuilt frame to the active session, or queues it for the next session.
    pub fn push_frame(&self, frame: CapturedVideoFrame) -> bool {
        let mut guard = lock_unpoisoned(&self.inner);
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
        let mut guard = lock_unpoisoned(&self.inner);
        if let Some(src) = guard.sources.iter_mut().find(|s| s.id == source_id) {
            src.width = width;
            src.height = height;
        }
        guard.active.as_ref().is_some_and(|session| {
            session
                .event_tx
                .try_send(CaptureSessionEvent::Resized { width, height })
                .is_ok()
        })
    }

    /// Emits an access-lost event on any active capture session.
    pub fn simulate_access_lost(&self, reason: impl Into<String>) -> bool {
        let guard = lock_unpoisoned(&self.inner);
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
        let guard = lock_unpoisoned(&self.inner);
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
        lock_unpoisoned(&self.inner).fail_next_starts = count;
    }

    /// Sets the restore token returned for started sessions.
    pub fn set_restore_token(&self, token: Option<String>) {
        lock_unpoisoned(&self.inner).restore_token = token;
    }

    /// Returns the number of successful `start_session` calls.
    pub fn start_count(&self) -> usize {
        lock_unpoisoned(&self.inner).start_count
    }

    /// Returns the active session's `source_id`, if any.
    pub fn active_source_id(&self) -> Option<String> {
        lock_unpoisoned(&self.inner)
            .active
            .as_ref()
            .filter(|s| !s.closed.load(Ordering::Acquire))
            .map(|s| s.source_id.clone())
    }

    /// Returns the configuration passed to the most recent `start_session`.
    pub fn last_config(&self) -> Option<ScreenCaptureConfig> {
        lock_unpoisoned(&self.inner).last_config.clone()
    }
}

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
        self.closed.store(true, Ordering::Release);
        let mut guard = lock_unpoisoned(&self.state);
        if guard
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
        lock_unpoisoned(&self.inner).backend_kind
    }

    fn enumerate_sources(&self) -> Result<Vec<CaptureSourceInfo>, EmumbleError> {
        Ok(lock_unpoisoned(&self.inner).sources.clone())
    }

    fn grab_thumbnail(&self, source_id: &str) -> Result<Option<ThumbnailPreview>, EmumbleError> {
        validate_non_empty_id("source_id", source_id)?;
        let guard = lock_unpoisoned(&self.inner);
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
        let mut guard = lock_unpoisoned(&self.inner);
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
