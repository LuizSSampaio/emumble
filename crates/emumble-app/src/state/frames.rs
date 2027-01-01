//! Latest-frame-only shared-pixel presentation for VDO.ninja video streams.

use std::collections::HashMap;
use std::sync::Arc;

use emumble_media::DecodedVideoFrame;
use rune::Pixels;

use crate::services::VdoDecodedFrameStore;

struct PresentedFrame {
    pixels: Pixels,
    rgba: Arc<[u8]>,
    width: u32,
    height: u32,
    pts_us: u64,
}

/// Holds one reusable Rune [`Pixels`] handle per stream, always updated with the latest frame.
#[derive(Default)]
pub struct VideoFramePresenter {
    frames: HashMap<String, PresentedFrame>,
}

impl VideoFramePresenter {
    pub fn new() -> Self {
        Self::default()
    }

    /// Uploads `rgba` as the latest frame for `stream_id`, reusing the existing pixel handle.
    pub fn push_shared(
        &mut self,
        stream_id: &str,
        width: u32,
        height: u32,
        pts_us: u64,
        rgba: Arc<[u8]>,
    ) -> bool {
        if let Some(existing) = self.frames.get_mut(stream_id) {
            if Arc::ptr_eq(&existing.rgba, &rgba)
                && existing.width == width
                && existing.height == height
            {
                return false;
            }
            existing.pixels.set_shared(width, height, Arc::clone(&rgba));
            existing.rgba = rgba;
            existing.width = width;
            existing.height = height;
            existing.pts_us = pts_us;
            return true;
        }
        let pixels = Pixels::from_shared(width, height, Arc::clone(&rgba));
        self.frames.insert(
            stream_id.to_owned(),
            PresentedFrame {
                pixels,
                rgba,
                width,
                height,
                pts_us,
            },
        );
        true
    }

    /// Pushes a decoded frame into the presenter.
    pub fn push_decoded(&mut self, stream_id: &str, frame: &DecodedVideoFrame) -> bool {
        self.push_shared(
            stream_id,
            frame.width,
            frame.height,
            frame.pts_us,
            Arc::clone(&frame.rgba8),
        )
    }

    /// Pulls each stream's newest decoded frame from `store` and evicts removed streams.
    pub fn sync_from_store(&mut self, store: &VdoDecodedFrameStore) -> bool {
        let active = store.stream_ids();
        let before = self.frames.len();
        self.retain_streams(&active);
        let mut changed = self.frames.len() != before;
        for stream_id in active {
            if let Some(frame) = store.latest(&stream_id) {
                changed |= self.push_decoded(&stream_id, &frame);
            }
        }
        changed
    }

    pub fn pixels(&self, stream_id: &str) -> Option<&Pixels> {
        self.frames.get(stream_id).map(|frame| &frame.pixels)
    }

    pub fn dimensions(&self, stream_id: &str) -> Option<(u32, u32)> {
        self.frames
            .get(stream_id)
            .filter(|frame| frame.width > 0 && frame.height > 0)
            .map(|frame| (frame.width, frame.height))
    }

    pub fn remove(&mut self, stream_id: &str) -> bool {
        self.frames.remove(stream_id).is_some()
    }

    pub fn retain_streams(&mut self, active: &[String]) {
        self.frames
            .retain(|stream_id, _| active.iter().any(|id| id == stream_id));
    }

    pub fn clear(&mut self) {
        self.frames.clear();
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }
}
