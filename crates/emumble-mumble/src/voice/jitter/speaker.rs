use std::collections::VecDeque;
use std::time::{Duration, Instant};

use bytes::Bytes;
use mumble_client_protocol::voice::VoicePacket;

use super::adaptive::{AdaptiveJitterTracker, infer_frames_10ms};
use super::decode::PendingFrame;
use super::{JitterConfig, PullOutcome};
use crate::voice::error::VoiceError;
use crate::voice::opus_codec::{OpusVoiceChannels, OpusVoiceDecoder};

const MAX_BUFFERED_PACKETS: usize = 64;
const MAX_FUTURE_SEQ_DELTA: i64 = 5_000;

#[derive(Clone, Debug)]
pub(super) struct BufferedPacket {
    pub seq: u64,
    pub payload: Bytes,
    pub frames_10ms: u64,
    pub is_last: bool,
}

/// Adaptive per-speaker Opus jitter buffer supporting Mumble `frame_ms / 10` sequence
/// strides, `u64` wraparound, reordering, duplicate/late discard, and Opus PLC.
#[derive(Debug)]
pub struct SpeakerJitterBuffer {
    pub(super) session_id: u32,
    pub(super) decoder: OpusVoiceDecoder,
    pub(super) pending: Option<PendingFrame>,
    pub(super) config: JitterConfig,
    pub(super) tracker: AdaptiveJitterTracker,
    queue: VecDeque<BufferedPacket>,
    pub(super) buffering: bool,
    pub(super) speaking: bool,
    pub(super) next_play_seq: Option<u64>,
    last_packet_at: Option<Instant>,
    pub(super) first_buffered_at: Option<Instant>,
    pub(super) last_stride_frames: u64,
    pub(super) consecutive_plc: u8,
    packets_accepted: u64,
    packets_late: u64,
    packets_duplicate: u64,
    pub(super) plc_frames: u64,
}

impl SpeakerJitterBuffer {
    pub fn new(
        session_id: u32,
        channels: OpusVoiceChannels,
        config: JitterConfig,
    ) -> Result<Self, VoiceError> {
        let config = config.clamped();
        let decoder = OpusVoiceDecoder::new(channels)?;
        let default_stride = u64::from((config.default_frame_ms / 10).max(1));
        Ok(Self {
            session_id,
            decoder,
            pending: None,
            tracker: AdaptiveJitterTracker::new(config.target_latency_ms),
            config,
            queue: VecDeque::new(),
            buffering: false,
            speaking: false,
            next_play_seq: None,
            last_packet_at: None,
            first_buffered_at: None,
            last_stride_frames: default_stride,
            consecutive_plc: 0,
            packets_accepted: 0,
            packets_late: 0,
            packets_duplicate: 0,
            plc_frames: 0,
        })
    }

    pub fn session_id(&self) -> u32 {
        self.session_id
    }

    pub fn is_speaking(&self) -> bool {
        self.speaking
    }

    pub fn target_latency_ms(&self) -> u16 {
        self.tracker.baseline_ms()
    }

    pub fn effective_latency_ms(&self) -> u16 {
        self.tracker.effective_ms()
    }

    pub fn queued_packets(&self) -> usize {
        self.queue.len()
    }

    pub fn late_discarded(&self) -> u64 {
        self.packets_late
    }

    pub fn duplicates_discarded(&self) -> u64 {
        self.packets_duplicate
    }

    pub fn plc_frames_generated(&self) -> u64 {
        self.plc_frames
    }

    /// Updates baseline target latency (`20..=80` ms).
    pub fn set_target_latency_ms(&mut self, ms: u16) {
        self.tracker.set_baseline_ms(ms);
        self.config.target_latency_ms = self.tracker.baseline_ms();
    }

    /// Inserts an inbound [`VoicePacket`], handling wraparound, late discard,
    /// duplicate filtering, and out-of-order insertion.
    pub fn push(&mut self, packet: VoicePacket, now: Instant) {
        let frames_10ms = infer_frames_10ms(&packet.payload, self.config.default_frame_ms);
        self.tracker.observe(packet.seq, now);

        if let Some(next_seq) = self.next_play_seq {
            let delta = (packet.seq.wrapping_sub(next_seq)) as i64;
            if delta < 0 {
                self.packets_late += 1;
                self.tracker.bump_on_late();
                return;
            }
            if delta > MAX_FUTURE_SEQ_DELTA {
                if self.queue.is_empty() {
                    self.next_play_seq = Some(packet.seq);
                } else {
                    return;
                }
            }
        }

        if self.queue.iter().any(|p| p.seq == packet.seq) {
            self.packets_duplicate += 1;
            return;
        }

        let insert_idx = self
            .queue
            .iter()
            .position(|existing| (packet.seq.wrapping_sub(existing.seq) as i64) < 0)
            .unwrap_or(self.queue.len());

        let adjusted_idx = if self.queue.len() >= MAX_BUFFERED_PACKETS {
            if insert_idx == 0 {
                self.packets_late += 1;
                return;
            }
            if let Some(dropped) = self.queue.pop_front() {
                let candidate_next = dropped.seq.wrapping_add(dropped.frames_10ms.max(1));
                let first_remaining_seq = if insert_idx == 1 {
                    packet.seq
                } else {
                    self.queue.front().map_or(packet.seq, |p| p.seq)
                };
                let clamped_next = if (candidate_next.wrapping_sub(first_remaining_seq) as i64) > 0
                {
                    first_remaining_seq
                } else {
                    candidate_next
                };
                if self
                    .next_play_seq
                    .is_none_or(|cur| (clamped_next.wrapping_sub(cur) as i64) > 0)
                {
                    self.next_play_seq = Some(clamped_next);
                }
            }
            insert_idx.saturating_sub(1).min(self.queue.len())
        } else {
            insert_idx.min(self.queue.len())
        };
        self.queue.insert(
            adjusted_idx,
            BufferedPacket {
                seq: packet.seq,
                payload: packet.payload,
                frames_10ms,
                is_last: packet.is_last,
            },
        );
        self.packets_accepted += 1;
        self.last_packet_at = Some(now);
        if self.first_buffered_at.is_none() {
            self.first_buffered_at = Some(now);
        }
        if self.next_play_seq.is_none() && !self.speaking {
            self.buffering = true;
        }
    }

    /// Pops one 10 ms playout step (decoded PCM, Opus PLC on gaps, or silence on end/timeout).
    pub(crate) fn pull(&mut self, now: Instant) -> Option<PullOutcome> {
        if !self.speaking && self.queue.is_empty() && self.pending.is_none() {
            return None;
        }

        if self.buffering {
            let effective_ms = u64::from(self.tracker.effective_ms());
            let buffered_ms: u64 = self.queue.iter().map(|p| p.frames_10ms * 10).sum();
            let has_terminator = self.queue.iter().any(|p| p.is_last);
            let waited_enough = self.first_buffered_at.is_some_and(|first| {
                now.saturating_duration_since(first) >= Duration::from_millis(effective_ms)
            });
            if buffered_ms < effective_ms && !has_terminator && !waited_enough {
                return None;
            }
            self.buffering = false;
            self.first_buffered_at = None;
            if self.next_play_seq.is_none() {
                self.next_play_seq = self.queue.front().map(|p| p.seq);
            }
        }

        if self.pending.is_some() {
            return self.emit_pending();
        }

        loop {
            let expected_seq = self.next_play_seq?;
            if let Some(front) = self.queue.front() {
                let delta = (front.seq.wrapping_sub(expected_seq)) as i64;
                if delta < 0 {
                    self.queue.pop_front();
                    self.packets_late += 1;
                    continue;
                }
                if delta == 0 {
                    let pkt = self.queue.pop_front()?;
                    return Some(self.decode_or_terminate(pkt));
                }
                if self.consecutive_plc < self.config.max_plc_frames {
                    return Some(self.begin_plc(expected_seq, false));
                }
                self.next_play_seq = Some(front.seq);
                self.consecutive_plc = 0;
                continue;
            }

            let timed_out = self.last_packet_at.is_some_and(|t| {
                now.saturating_duration_since(t) >= self.config.inactivity_timeout
            });
            if timed_out || self.consecutive_plc >= self.config.max_plc_frames {
                let silence = self.make_silence_frame();
                let was_speaking = self.speaking;
                self.finish_talkspurt();
                return Some(PullOutcome {
                    frame: Some(silence),
                    speaking_transition: was_speaking.then_some(false),
                });
            }
            return Some(self.begin_plc(expected_seq, false));
        }
    }

    /// Drains buffered audio immediately (used when `self_deaf == true`) and returns
    /// whether the speaker transitioned from speaking to silent.
    pub(crate) fn drain_deaf(&mut self) -> bool {
        let was_speaking = self.speaking;
        self.queue.clear();
        self.finish_talkspurt();
        was_speaking
    }
}
