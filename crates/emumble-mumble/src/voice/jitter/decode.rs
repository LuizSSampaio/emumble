use super::speaker::{BufferedPacket, SpeakerJitterBuffer};
use super::{PullOutcome, SpeakerPcmFrame};
use crate::voice::opus_codec::{OPUS_SAMPLE_RATE_HZ, SAMPLES_PER_10MS};

#[derive(Debug)]
pub(super) struct PendingFrame {
    pcm: Vec<f32>,
    channels: usize,
    offset_frames: usize,
    total_frames: usize,
    is_plc: bool,
    is_silence: bool,
    end_after: bool,
}

impl SpeakerJitterBuffer {
    pub(super) fn decode_or_terminate(&mut self, pkt: BufferedPacket) -> PullOutcome {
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

    pub(super) fn begin_plc(&mut self, expected_seq: u64, end_after: bool) -> PullOutcome {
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

    pub(super) fn emit_pending(&mut self) -> Option<PullOutcome> {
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

    pub(super) fn make_silence_frame(&self) -> SpeakerPcmFrame {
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

    pub(super) fn finish_talkspurt(&mut self) {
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
