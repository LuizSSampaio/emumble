//! Capture frame pacer enforcing monotonic `pts_us` and static-desktop re-pacing.

use std::time::{Duration, Instant};

use crate::traits::{CapturedVideoFrame, MAX_FPS, MediaError};

/// Monotonic frame pacer and last-frame cache for screen/window capture streams.
#[derive(Debug, Clone)]
pub struct CapturePacer {
    start: Instant,
    target_fps: u32,
    last_pts_us: Option<u64>,
    last_frame: Option<CapturedVideoFrame>,
    published_frames: u64,
    repaced_frames: u64,
}

impl CapturePacer {
    /// Creates a new capture pacer targeting `target_fps` (`1..=240`).
    pub fn new(target_fps: u32) -> Result<Self, MediaError> {
        validate_fps(target_fps)?;
        Ok(Self {
            start: Instant::now(),
            target_fps,
            last_pts_us: None,
            last_frame: None,
            published_frames: 0,
            repaced_frames: 0,
        })
    }

    /// Returns the configured target FPS.
    pub const fn target_fps(&self) -> u32 {
        self.target_fps
    }

    /// Updates the target FPS (`1..=240`).
    pub fn set_target_fps(&mut self, target_fps: u32) -> Result<(), MediaError> {
        validate_fps(target_fps)?;
        self.target_fps = target_fps;
        Ok(())
    }

    /// Returns the pacing interval corresponding to `target_fps`.
    pub fn frame_interval(&self) -> Duration {
        Duration::from_nanos(1_000_000_000 / u64::from(self.target_fps))
    }

    /// Computes the next strictly monotonic presentation timestamp in microseconds.
    pub fn next_pts_us(&mut self) -> u64 {
        let elapsed_us = u64::try_from(self.start.elapsed().as_micros()).unwrap_or(u64::MAX);
        let pts = match self.last_pts_us {
            Some(prev) if elapsed_us <= prev => prev.saturating_add(1),
            _ => elapsed_us,
        };
        self.last_pts_us = Some(pts);
        pts
    }

    /// Validates `frame`, stamps a monotonic `pts_us`, caches it, and returns it for publication.
    pub fn accept_frame(
        &mut self,
        mut frame: CapturedVideoFrame,
    ) -> Result<CapturedVideoFrame, MediaError> {
        frame.meta.validate()?;
        let required = frame.meta.required_buffer_bytes()?;
        if frame.data.len() < required {
            return Err(MediaError::InvalidFrame(format!(
                "captured frame length {} is smaller than required {required} bytes",
                frame.data.len()
            )));
        }
        frame.meta.pts_us = self.next_pts_us();
        self.last_frame = Some(frame.clone());
        self.published_frames = self.published_frames.saturating_add(1);
        Ok(frame)
    }

    /// Re-emits the most recently accepted frame with a fresh monotonic `pts_us`.
    ///
    /// Used when the desktop is static (`WAIT_TIMEOUT`) or during transient `AccessLost` recovery.
    pub fn repace_last_frame(&mut self) -> Option<CapturedVideoFrame> {
        let mut frame = self.last_frame.clone()?;
        frame.meta.pts_us = self.next_pts_us();
        self.repaced_frames = self.repaced_frames.saturating_add(1);
        self.published_frames = self.published_frames.saturating_add(1);
        Some(frame)
    }

    /// Clears the cached last frame.
    pub fn clear_last_frame(&mut self) {
        self.last_frame = None;
    }

    /// Returns a reference to the most recently accepted frame, if any.
    pub fn last_frame(&self) -> Option<&CapturedVideoFrame> {
        self.last_frame.as_ref()
    }

    /// Returns total published frames (fresh + re-paced).
    pub const fn published_frames(&self) -> u64 {
        self.published_frames
    }

    /// Returns total re-paced frames emitted during static timeouts or recovery.
    pub const fn repaced_frames(&self) -> u64 {
        self.repaced_frames
    }
}

fn validate_fps(target_fps: u32) -> Result<(), MediaError> {
    if target_fps == 0 || target_fps > MAX_FPS {
        return Err(MediaError::InvalidParameter(format!(
            "target_fps {target_fps} must be within 1..={MAX_FPS}"
        )));
    }
    Ok(())
}
