//! Deterministic in-memory HAL mocks for headless screen capture and loopback testing.

mod capture_hal;
mod loopback_hal;

pub use capture_hal::MockScreenCaptureHal;
pub use loopback_hal::MockLoopbackHal;
