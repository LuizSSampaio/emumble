use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::time::Instant;

use mumble_client_protocol::voice::VoicePacket;

use super::{
    JitterConfig, MAX_JITTER_LATENCY_MS, MIN_JITTER_LATENCY_MS, SpeakerJitterBuffer,
    SpeakerPcmFrame,
};
use crate::voice::error::VoiceError;
use crate::voice::opus_codec::OpusVoiceChannels;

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
        if matches!(frame_ms, 10 | 20) {
            self.config.default_frame_ms = frame_ms;
        }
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
