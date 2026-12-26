//! Deterministic in-memory HAL mocks for headless screen capture and loopback testing.

mod capture_hal;
mod loopback_hal;
mod state;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use self::state::{CaptureMockState, LoopbackMockState};

/// Deterministic in-memory [`crate::hal::ScreenCaptureHal`] for headless tests.
#[derive(Debug, Clone)]
pub struct MockScreenCaptureHal {
    inner: Arc<Mutex<CaptureMockState>>,
}

impl Default for MockScreenCaptureHal {
    fn default() -> Self {
        Self::new()
    }
}

/// Deterministic in-memory [`crate::hal::LoopbackHal`] for headless tests.
#[derive(Debug, Clone)]
pub struct MockLoopbackHal {
    inner: Arc<Mutex<LoopbackMockState>>,
}

impl Default for MockLoopbackHal {
    fn default() -> Self {
        Self::new()
    }
}

pub(crate) fn mark_closed(flag: &AtomicBool) {
    flag.store(true, Ordering::Release);
}
