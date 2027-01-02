//! Adaptive per-speaker Opus jitter buffer, RFC 3550 tracker, and frame decoding/PLC.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use bytes::Bytes;
use mumble_client_protocol::voice::VoicePacket;

use super::{
    JitterConfig, MAX_JITTER_LATENCY_MS, MIN_JITTER_LATENCY_MS, PullOutcome, SpeakerPcmFrame,
};
use crate::voice::VoiceError;
use crate::voice::codec::{
    OPUS_SAMPLE_RATE_HZ, OpusVoiceChannels, OpusVoiceDecoder, SAMPLES_PER_10MS,
};

const MAX_BUFFERED_PACKETS: usize = 64;
const MAX_FUTURE_SEQ_DELTA: i64 = 5_000;

/// RFC 3550-style inter-arrival jitter tracker adjusting target latency within `20..=80` ms.
#[derive(Clone, Debug)]
struct AdaptiveJitterTracker {
    baseline_ms: u16,
    effective_ms: u16,
    last_arrival: Option<(u64, Instant)>,
    jitter_estimate_ms: f32,
}

impl AdaptiveJitterTracker {
    fn new(baseline_ms: u16) -> Self {
        let clamped = baseline_ms.clamp(MIN_JITTER_LATENCY_MS, MAX_JITTER_LATENCY_MS);
        Self {
            baseline_ms: clamped,
            effective_ms: clamped,
            last_arrival: None,
            jitter_estimate_ms: 0.0,
        }
    }

    fn baseline_ms(&self) -> u16 {
        self.baseline_ms
    }

    fn effective_ms(&self) -> u16 {
        self.effective_ms
    }

    fn set_baseline_ms(&mut self, ms: u16) {
        let clamped = ms.clamp(MIN_JITTER_LATENCY_MS, MAX_JITTER_LATENCY_MS);
        self.baseline_ms = clamped;
        self.effective_ms = clamped;
    }

    fn bump_on_late(&mut self) {
        self.effective_ms = (self.effective_ms + 10).min(MAX_JITTER_LATENCY_MS);
    }

    fn reset_talkspurt(&mut self) {
        self.last_arrival = None;
    }

    fn observe(&mut self, seq: u64, now: Instant) {
        if let Some((prev_seq, prev_at)) = self.last_arrival {
            let seq_delta = (seq.wrapping_sub(prev_seq)) as i64;
            if seq_delta > 0 && seq_delta <= 500 {
                let expected_ms = (seq_delta as f32) * 10.0;
                let actual_ms = now.saturating_duration_since(prev_at).as_secs_f32() * 1000.0;
                let diff = (actual_ms - expected_ms).abs();
                self.jitter_estimate_ms += (diff - self.jitter_estimate_ms) / 16.0;
                let target_f =
                    (f32::from(self.baseline_ms) + self.jitter_estimate_ms * 2.0).round();
                let adaptive = target_f.clamp(
                    f32::from(MIN_JITTER_LATENCY_MS),
                    f32::from(MAX_JITTER_LATENCY_MS),
                ) as u16;
                self.effective_ms = adaptive.clamp(self.baseline_ms, MAX_JITTER_LATENCY_MS);
            }
        }
        self.last_arrival = Some((seq, now));
    }
}

/// Inspects an Opus packet's TOC header without modifying decoder state to return its
/// duration in 10 ms units.
fn infer_frames_10ms(payload: &[u8], default_frame_ms: u16) -> u64 {
    if payload.is_empty() {
        return 0;
    }
    if let Ok(samples) = opus::packet::get_nb_samples(payload, OPUS_SAMPLE_RATE_HZ) {
        return u64::try_from((samples / SAMPLES_PER_10MS).max(1)).unwrap_or(1);
    }
    u64::from((default_frame_ms / 10).max(1))
}

#[derive(Debug)]
struct PendingFrame {
    pcm: Vec<f32>,
    channels: usize,
    offset_frames: usize,
    total_frames: usize,
    is_plc: bool,
    is_silence: bool,
    end_after: bool,
}

#[derive(Clone, Debug)]
struct BufferedPacket {
    seq: u64,
    payload: Bytes,
    frames_10ms: u64,
    is_last: bool,
}

/// Adaptive per-speaker Opus jitter buffer supporting Mumble `frame_ms / 10` sequence
/// strides, `u64` wraparound, reordering, duplicate/late discard, and Opus PLC.
#[derive(Debug)]
pub struct SpeakerJitterBuffer {
    session_id: u32,
    decoder: OpusVoiceDecoder,
    pending: Option<PendingFrame>,
    config: JitterConfig,
    tracker: AdaptiveJitterTracker,
    queue: VecDeque<BufferedPacket>,
    buffering: bool,
    speaking: bool,
    next_play_seq: Option<u64>,
    last_packet_at: Option<Instant>,
    first_buffered_at: Option<Instant>,
    last_stride_frames: u64,
    consecutive_plc: u8,
    packets_late: u64,
    packets_duplicate: u64,
    plc_frames: u64,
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
    pub(super) fn drain_deaf(&mut self) -> bool {
        let was_speaking = self.speaking;
        self.queue.clear();
        self.finish_talkspurt();
        was_speaking
    }

    fn decode_or_terminate(&mut self, pkt: BufferedPacket) -> PullOutcome {
        if pkt.payload.is_empty() {
            let silence = self.make_silence_frame();
            let was_speaking = self.speaking;
            self.finish_talkspurt();
            return PullOutcome {
                frame: Some(silence),
                speaking_transition: was_speaking.then_some(false),
            };
        }

        let mut pcm = Vec::new();
        match self.decoder.decode_packet(&pkt.payload, &mut pcm) {
            Ok(samples_per_ch) => {
                let stride = u64::try_from((samples_per_ch / SAMPLES_PER_10MS).max(1)).unwrap_or(1);
                self.last_stride_frames = stride;
                self.consecutive_plc = 0;
                self.next_play_seq = Some(pkt.seq.wrapping_add(stride));
                self.pending = Some(PendingFrame {
                    pcm,
                    channels: self.decoder.channels().count(),
                    offset_frames: 0,
                    total_frames: samples_per_ch.max(1),
                    is_plc: false,
                    is_silence: false,
                    end_after: pkt.is_last,
                });
                self.emit_pending().expect("pending frame")
            }
            Err(_) => self.begin_plc(pkt.seq, pkt.is_last),
        }
    }

    fn begin_plc(&mut self, expected_seq: u64, end_after: bool) -> PullOutcome {
        let plc_samples = (self.last_stride_frames as usize) * SAMPLES_PER_10MS;
        let ch = self.decoder.channels().count();
        let mut pcm = Vec::new();
        if self.decoder.decode_plc(plc_samples, &mut pcm).is_err() {
            pcm.resize(plc_samples * ch, 0.0);
        }
        let total_frames = (pcm.len() / ch).max(1);
        self.consecutive_plc = self.consecutive_plc.saturating_add(1);
        self.plc_frames += 1;
        self.next_play_seq = Some(expected_seq.wrapping_add(self.last_stride_frames));
        self.pending = Some(PendingFrame {
            pcm,
            channels: ch,
            offset_frames: 0,
            total_frames,
            is_plc: true,
            is_silence: false,
            end_after,
        });
        self.emit_pending().expect("pending PLC frame")
    }

    fn emit_pending(&mut self) -> Option<PullOutcome> {
        let (pcm, channels, is_plc, is_silence, done, end_after) = {
            let pending = self.pending.as_mut()?;
            let ch = pending.channels;
            let remaining = pending.total_frames.saturating_sub(pending.offset_frames);
            let chunk_frames = remaining.min(SAMPLES_PER_10MS);
            let start = pending.offset_frames * ch;
            let end = start + chunk_frames * ch;
            let pcm = pending
                .pcm
                .get(start..end)
                .map(<[f32]>::to_vec)
                .unwrap_or_else(|| vec![0.0; chunk_frames * ch]);
            pending.offset_frames += chunk_frames;
            let done = pending.offset_frames >= pending.total_frames;
            (
                pcm,
                ch,
                pending.is_plc,
                pending.is_silence,
                done,
                pending.end_after,
            )
        };
        if done {
            self.pending = None;
        }
        let frame = SpeakerPcmFrame {
            session_id: self.session_id,
            sample_rate: OPUS_SAMPLE_RATE_HZ,
            channels,
            pcm,
            is_plc,
            is_silence,
        };
        let was_speaking = self.speaking;
        if done && end_after {
            self.finish_talkspurt();
            return Some(PullOutcome {
                frame: Some(frame),
                speaking_transition: was_speaking.then_some(false),
            });
        }
        if !is_silence && !was_speaking {
            self.speaking = true;
            return Some(PullOutcome {
                frame: Some(frame),
                speaking_transition: Some(true),
            });
        }
        Some(PullOutcome {
            frame: Some(frame),
            speaking_transition: None,
        })
    }

    fn make_silence_frame(&self) -> SpeakerPcmFrame {
        let ch = self.decoder.channels().count();
        SpeakerPcmFrame {
            session_id: self.session_id,
            sample_rate: OPUS_SAMPLE_RATE_HZ,
            channels: ch,
            pcm: vec![0.0; SAMPLES_PER_10MS * ch],
            is_plc: false,
            is_silence: true,
        }
    }

    fn finish_talkspurt(&mut self) {
        self.speaking = false;
        self.buffering = false;
        self.next_play_seq = None;
        self.first_buffered_at = None;
        self.consecutive_plc = 0;
        self.pending = None;
        self.tracker.reset_talkspurt();
        let _ = self.decoder.reset();
    }
}
