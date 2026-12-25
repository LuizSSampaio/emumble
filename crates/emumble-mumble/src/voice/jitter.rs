mod adaptive;
mod decode;
mod pool;
mod speaker;

use std::time::Duration;

pub use pool::JitterBufferPool;
pub use speaker::SpeakerJitterBuffer;

/// Minimum adaptive jitter buffer target latency (ms).
pub const MIN_JITTER_LATENCY_MS: u16 = 20;
/// Maximum adaptive jitter buffer target latency (ms).
pub const MAX_JITTER_LATENCY_MS: u16 = 80;
/// Default adaptive jitter buffer target latency (ms).
pub const DEFAULT_JITTER_LATENCY_MS: u16 = 40;
/// Default maximum consecutive PLC frames before ending a talkspurt.
pub const DEFAULT_MAX_PLC_FRAMES: u8 = 5;
/// Default inactivity timeout before ending an active talkspurt.
pub const DEFAULT_INACTIVITY_TIMEOUT: Duration = Duration::from_millis(200);

/// Configuration for per-speaker adaptive Opus jitter buffers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JitterConfig {
    pub target_latency_ms: u16,
    pub max_plc_frames: u8,
    pub inactivity_timeout: Duration,
    pub default_frame_ms: u16,
}

impl Default for JitterConfig {
    fn default() -> Self {
        Self {
            target_latency_ms: DEFAULT_JITTER_LATENCY_MS,
            max_plc_frames: DEFAULT_MAX_PLC_FRAMES,
            inactivity_timeout: DEFAULT_INACTIVITY_TIMEOUT,
            default_frame_ms: 20,
        }
    }
}

impl JitterConfig {
    /// Clamps `target_latency_ms` into the supported `20..=80` ms window.
    pub fn clamped(mut self) -> Self {
        self.target_latency_ms = self
            .target_latency_ms
            .clamp(MIN_JITTER_LATENCY_MS, MAX_JITTER_LATENCY_MS);
        if !matches!(self.default_frame_ms, 10 | 20) {
            self.default_frame_ms = 20;
        }
        self
    }
}

/// One decoded (or concealed/silence) 48 kHz PCM frame for a speaker.
#[derive(Clone, Debug, PartialEq)]
pub struct SpeakerPcmFrame {
    pub session_id: u32,
    pub sample_rate: u32,
    pub channels: usize,
    pub pcm: Vec<f32>,
    pub is_plc: bool,
    pub is_silence: bool,
}

/// Outcome of pulling one step from a speaker jitter buffer.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PullOutcome {
    pub frame: Option<SpeakerPcmFrame>,
    pub speaking_transition: Option<bool>,
}
