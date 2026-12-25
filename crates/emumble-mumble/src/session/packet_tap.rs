//! Control-channel packet tap and `SuggestConfig` protobuf decoder.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use mumble_client_protocol::framing::MessageType;
use mumble_client_protocol::{PacketTap, TapDirection, TappedFrame, proto};
use prost::Message as _;

use super::SessionError;

/// Packet tap observing control frames (including `SuggestConfig` wire frames).
#[derive(Debug)]
pub struct SessionPacketTap {
    enabled: AtomicBool,
    suggest_config_frames: AtomicU64,
}

impl Default for SessionPacketTap {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionPacketTap {
    pub fn new() -> Self {
        Self {
            enabled: AtomicBool::new(true),
            suggest_config_frames: AtomicU64::new(0),
        }
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::Release);
    }

    pub fn suggest_config_frames_seen(&self) -> u64 {
        self.suggest_config_frames.load(Ordering::Acquire)
    }
}

impl PacketTap for SessionPacketTap {
    fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Acquire)
    }

    fn on_frame(&self, frame: TappedFrame) {
        if frame.direction == TapDirection::Received
            && frame.kind == MessageType::SuggestConfig as u16
        {
            self.suggest_config_frames.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Decodes a raw `SuggestConfig` protobuf payload from a `MessageType::SuggestConfig` frame.
pub fn decode_suggest_config(payload: &[u8]) -> Result<proto::SuggestConfig, SessionError> {
    Ok(proto::SuggestConfig::decode(payload)?)
}
