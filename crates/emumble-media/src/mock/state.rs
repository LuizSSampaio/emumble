//! Shared internal state for [`super::MockScreenCaptureHal`] and [`super::MockLoopbackHal`].

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use tokio::sync::mpsc;

use crate::hal::{CaptureSessionEvent, LoopbackSessionEvent, RawLoopbackChunk};
use crate::platform::ScreenCaptureBackendKind;
use crate::traits::{
    CaptureSourceInfo, CaptureSourceKind, CapturedVideoFrame, LOOPBACK_CHANNELS,
    LOOPBACK_SAMPLE_RATE_HZ, LoopbackAudioConfig, LoopbackSourceInfo, ScreenCaptureConfig,
    ThumbnailPreview,
};

#[derive(Debug)]
pub(super) struct ActiveCaptureSlot {
    pub source_id: String,
    pub frame_tx: mpsc::Sender<CapturedVideoFrame>,
    pub event_tx: mpsc::Sender<CaptureSessionEvent>,
    pub closed: Arc<AtomicBool>,
}

#[derive(Debug)]
pub(super) struct CaptureMockState {
    pub backend_kind: ScreenCaptureBackendKind,
    pub sources: Vec<CaptureSourceInfo>,
    pub thumbnails: HashMap<String, ThumbnailPreview>,
    pub pending_frames: VecDeque<CapturedVideoFrame>,
    pub active: Option<ActiveCaptureSlot>,
    pub fail_next_starts: usize,
    pub start_count: usize,
    pub restore_token: Option<String>,
    pub last_config: Option<ScreenCaptureConfig>,
}

impl CaptureMockState {
    pub(super) fn with_default_sources() -> Self {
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

#[derive(Debug)]
pub(super) struct ActiveLoopbackSlot {
    pub device_id: String,
    pub raw_tx: mpsc::Sender<RawLoopbackChunk>,
    pub event_tx: mpsc::Sender<LoopbackSessionEvent>,
    pub closed: Arc<AtomicBool>,
}

#[derive(Debug)]
pub(super) struct LoopbackMockState {
    pub sources: Vec<LoopbackSourceInfo>,
    pub pending_chunks: VecDeque<RawLoopbackChunk>,
    pub active: Option<ActiveLoopbackSlot>,
    pub fail_next_starts: usize,
    pub start_count: usize,
    pub last_config: Option<LoopbackAudioConfig>,
}

impl LoopbackMockState {
    pub(super) fn with_default_sources() -> Self {
        Self {
            sources: vec![LoopbackSourceInfo {
                id: "mock-loopback-default".to_owned(),
                name: "Mock System Output Monitor".to_owned(),
                is_default: true,
                sample_rate_hz: LOOPBACK_SAMPLE_RATE_HZ,
                channels: LOOPBACK_CHANNELS,
                is_monitor: true,
            }],
            pending_chunks: VecDeque::new(),
            active: None,
            fail_next_starts: 0,
            start_count: 0,
            last_config: None,
        }
    }
}
