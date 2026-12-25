use super::speaker::{BufferedPacket, SpeakerJitterBuffer};
use super::{PullOutcome, SpeakerPcmFrame};
use crate::voice::opus_codec::{OPUS_SAMPLE_RATE_HZ, SAMPLES_PER_10MS};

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
                let was_speaking = self.speaking;
                let frame = SpeakerPcmFrame {
                    session_id: self.session_id,
                    sample_rate: OPUS_SAMPLE_RATE_HZ,
                    channels: self.decoder.channels().count(),
                    pcm,
                    is_plc: false,
                    is_silence: false,
                };
                if pkt.is_last {
                    self.finish_talkspurt();
                    return PullOutcome {
                        frame: Some(frame),
                        speaking_transition: was_speaking.then_some(false),
                    };
                }
                self.speaking = true;
                PullOutcome {
                    frame: Some(frame),
                    speaking_transition: (!was_speaking).then_some(true),
                }
            }
            Err(_) => {
                let mut outcome = self.emit_plc(pkt.seq);
                if pkt.is_last {
                    let was_speaking = self.speaking;
                    self.finish_talkspurt();
                    outcome.speaking_transition = was_speaking.then_some(false);
                }
                outcome
            }
        }
    }

    pub(super) fn emit_plc(&mut self, expected_seq: u64) -> PullOutcome {
        let plc_samples = (self.last_stride_frames as usize) * SAMPLES_PER_10MS;
        let mut pcm = Vec::new();
        if self.decoder.decode_plc(plc_samples, &mut pcm).is_err() {
            pcm.resize(plc_samples * self.decoder.channels().count(), 0.0);
        }
        self.consecutive_plc = self.consecutive_plc.saturating_add(1);
        self.plc_frames += 1;
        self.next_play_seq = Some(expected_seq.wrapping_add(self.last_stride_frames));
        let was_speaking = self.speaking;
        self.speaking = true;
        PullOutcome {
            frame: Some(SpeakerPcmFrame {
                session_id: self.session_id,
                sample_rate: OPUS_SAMPLE_RATE_HZ,
                channels: self.decoder.channels().count(),
                pcm,
                is_plc: true,
                is_silence: false,
            }),
            speaking_transition: (!was_speaking).then_some(true),
        }
    }

    pub(super) fn make_silence_frame(&self) -> SpeakerPcmFrame {
        let samples = (self.last_stride_frames as usize) * SAMPLES_PER_10MS;
        let ch = self.decoder.channels().count();
        SpeakerPcmFrame {
            session_id: self.session_id,
            sample_rate: OPUS_SAMPLE_RATE_HZ,
            channels: ch,
            pcm: vec![0.0; samples * ch],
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
        self.tracker.reset_talkspurt();
        let _ = self.decoder.reset();
    }
}
