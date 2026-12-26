//! Thread-safe store holding the latest decoded `RGBA8` video frame per `stream_id`.

use std::collections::HashMap;
use std::sync::Mutex;

use emumble_media::DecodedVideoFrame;

/// Thread-safe store holding the latest decoded `RGBA8` video frame per `stream_id`.
#[derive(Debug, Default)]
pub struct VdoDecodedFrameStore {
    frames: Mutex<HashMap<String, DecodedVideoFrame>>,
}

impl VdoDecodedFrameStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&self, stream_id: String, frame: DecodedVideoFrame) {
        self.frames
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(stream_id, frame);
    }

    pub fn latest(&self, stream_id: &str) -> Option<DecodedVideoFrame> {
        self.frames
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(stream_id)
            .cloned()
    }

    pub fn remove(&self, stream_id: &str) -> bool {
        self.frames
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(stream_id)
            .is_some()
    }

    pub fn clear(&self) {
        self.frames
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    pub fn stream_ids(&self) -> Vec<String> {
        self.frames
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .keys()
            .cloned()
            .collect()
    }
}
