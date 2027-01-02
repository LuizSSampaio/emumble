//! Per-speaker adaptive Opus jitter buffer pool and shared jitter configuration DTOs.

mod speaker;

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::time::{Duration, Instant};

use mumble_client_protocol::voice::VoicePacket;

use super::codec::OpusVoiceChannels;
use super::{VoiceError, validate_frame_ms};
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
        if validate_frame_ms(self.default_frame_ms).is_err() {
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
    pub(crate) frame: Option<SpeakerPcmFrame>,
    pub(crate) speaking_transition: Option<bool>,
}

/// Pool of per-speaker adaptive Opus jitter buffers keyed by `session_id: u32`.
#[derive(Debug)]
pub struct JitterBufferPool {
    speakers: BTreeMap<u32, SpeakerJitterBuffer>,
    channels: OpusVoiceChannels,
    config: JitterConfig,
}

impl JitterBufferPool {
    pub fn new(channels: OpusVoiceChannels, config: JitterConfig) -> Self {
        Self {
            speakers: BTreeMap::new(),
            channels,
            config: config.clamped(),
        }
    }

    pub fn target_latency_ms(&self) -> u16 {
        self.config.target_latency_ms
    }

    /// Updates target latency (`20..=80` ms) for future and existing speaker buffers.
    pub fn set_target_latency_ms(&mut self, ms: u16) {
        let clamped = ms.clamp(MIN_JITTER_LATENCY_MS, MAX_JITTER_LATENCY_MS);
        self.config.target_latency_ms = clamped;
        for buf in self.speakers.values_mut() {
            buf.set_target_latency_ms(clamped);
        }
    }

    /// Updates the default frame duration (`10` or `20` ms) used for fallback sizing.
    pub fn set_default_frame_ms(&mut self, frame_ms: u16) {
        if validate_frame_ms(frame_ms).is_ok() {
            self.config.default_frame_ms = frame_ms;
        }
    }

    /// Clears all per-speaker jitter buffers and decoders (used when detaching a transport).
    pub fn clear(&mut self) {
        self.speakers.clear();
    }

    /// Pushes an inbound [`VoicePacket`] into its speaker's jitter buffer.
    pub fn push(&mut self, packet: VoicePacket, now: Instant) -> Result<(), VoiceError> {
        let session = packet.session;
        let channels = self.channels;
        let config = self.config.clone();
        match self.speakers.entry(session) {
            Entry::Occupied(mut slot) => slot.get_mut().push(packet, now),
            Entry::Vacant(slot) => {
                let mut buf = SpeakerJitterBuffer::new(session, channels, config)?;
                buf.push(packet, now);
                slot.insert(buf);
            }
        }
        Ok(())
    }

    /// Pulls one playout frame per active speaker into `out`, returning `(session_id, speaking)`
    /// state transitions.
    pub fn pull(&mut self, out: &mut Vec<SpeakerPcmFrame>, now: Instant) -> Vec<(u32, bool)> {
        let mut transitions = Vec::new();
        for (&session, buf) in &mut self.speakers {
            if let Some(outcome) = buf.pull(now) {
                if let Some(frame) = outcome.frame {
                    out.push(frame);
                }
                if let Some(speaking) = outcome.speaking_transition {
                    transitions.push((session, speaking));
                }
            }
        }
        transitions
    }

    /// Drains all buffered audio when `self_deaf == true`, returning `(session, false)`
    /// transitions for any previously speaking users.
    pub fn drain_deaf(&mut self) -> Vec<(u32, bool)> {
        let mut transitions = Vec::new();
        for (&session, buf) in &mut self.speakers {
            if buf.drain_deaf() {
                transitions.push((session, false));
            }
        }
        transitions
    }

    /// Removes a speaker (e.g. on `UserRemove`) and returns `true` if they were speaking
    /// so callers can emit `SpeakerVoiceState { session, speaking: false }`.
    pub fn remove_speaker(&mut self, session_id: u32) -> bool {
        self.speakers
            .remove(&session_id)
            .is_some_and(|buf| buf.is_speaking())
    }

    pub fn speaker(&self, session_id: u32) -> Option<&SpeakerJitterBuffer> {
        self.speakers.get(&session_id)
    }

    pub fn active_speakers(&self) -> usize {
        self.speakers.values().filter(|s| s.is_speaking()).count()
    }
}
