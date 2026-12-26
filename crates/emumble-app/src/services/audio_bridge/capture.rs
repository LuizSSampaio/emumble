//! Capture frame accumulation for 10 ms and 20 ms Opus packetization.

use emumble_audio::INTERNAL_FRAME_SAMPLES_MONO;
use emumble_core::EmumbleError;
use emumble_mumble::LiveMumbleClient;

const OPUS_20MS_SAMPLES: usize = INTERNAL_FRAME_SAMPLES_MONO * 2;

#[derive(Debug)]
pub(super) struct CaptureAccumulator {
    opus_frame_ms: u16,
    half_frame_48k: Vec<f32>,
    was_transmitting: bool,
}

impl CaptureAccumulator {
    pub(super) fn new(opus_frame_ms: u16) -> Self {
        Self {
            opus_frame_ms: normalize_frame_ms(opus_frame_ms),
            half_frame_48k: Vec::with_capacity(OPUS_20MS_SAMPLES),
            was_transmitting: false,
        }
    }

    pub(super) fn set_frame_ms(&mut self, frame_ms: u16) {
        let normalized = normalize_frame_ms(frame_ms);
        if self.opus_frame_ms != normalized {
            self.opus_frame_ms = normalized;
            self.half_frame_48k.clear();
        }
    }

    pub(super) fn reset(&mut self) {
        self.half_frame_48k.clear();
        self.was_transmitting = false;
    }

    pub(super) fn push(
        &mut self,
        mumble: &LiveMumbleClient,
        pcm_48khz_mono: &[f32],
        transmitting: bool,
    ) -> Result<(), EmumbleError> {
        if self.opus_frame_ms == 10 {
            self.half_frame_48k.clear();
            if transmitting {
                self.was_transmitting = true;
                return mumble.push_capture_pcm(pcm_48khz_mono, true);
            }
            if self.was_transmitting {
                self.was_transmitting = false;
                return mumble.push_capture_pcm(&[], false);
            }
            return Ok(());
        }

        if transmitting {
            self.was_transmitting = true;
            self.half_frame_48k.extend_from_slice(pcm_48khz_mono);
            while self.half_frame_48k.len() >= OPUS_20MS_SAMPLES {
                let frame: Vec<f32> = self.half_frame_48k.drain(..OPUS_20MS_SAMPLES).collect();
                mumble.push_capture_pcm(&frame, true)?;
            }
            return Ok(());
        }

        if !self.half_frame_48k.is_empty() {
            if self.was_transmitting {
                self.half_frame_48k.resize(OPUS_20MS_SAMPLES, 0.0);
                let res = mumble.push_capture_pcm(&self.half_frame_48k, true);
                self.half_frame_48k.clear();
                res?;
            } else {
                self.half_frame_48k.clear();
            }
        }

        if self.was_transmitting {
            self.was_transmitting = false;
            return mumble.push_capture_pcm(&[], false);
        }
        Ok(())
    }
}

fn normalize_frame_ms(frame_ms: u16) -> u16 {
    if frame_ms == 10 { 10 } else { 20 }
}
