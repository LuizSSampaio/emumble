//! Per-speaker PCM staging so packet-sized playback frames are rendered as exact 10 ms quanta.

use emumble_core::ids::UserKey;

use crate::ports::SpeakerAudioFrame;
use crate::traits::INTERNAL_FRAME_SAMPLES_MONO;

#[derive(Default)]
pub(super) struct SpeakerBuffers {
    speakers: Vec<BufferedSpeaker>,
}

struct BufferedSpeaker {
    user: UserKey,
    session_id: u32,
    channels: u16,
    pcm: Vec<f32>,
    offset: usize,
}

impl SpeakerBuffers {
    pub(super) fn new() -> Self {
        Self {
            speakers: Vec::with_capacity(16),
        }
    }

    /// Appends newly pulled playback frames to each speaker's remaining PCM queue.
    pub(super) fn stage(&mut self, frames: &mut Vec<SpeakerAudioFrame>) {
        for frame in frames.drain(..) {
            if frame.channels == 0 || frame.pcm_48khz.is_empty() {
                continue;
            }
            let pos = self
                .speakers
                .iter()
                .position(|s| s.session_id == frame.session_id);
            let slot = match pos {
                Some(idx)
                    if self.speakers[idx].channels == frame.channels
                        && self.speakers[idx].user == frame.user =>
                {
                    &mut self.speakers[idx]
                }
                Some(idx) => {
                    let slot = &mut self.speakers[idx];
                    slot.pcm.clear();
                    slot.offset = 0;
                    slot.user = frame.user.clone();
                    slot.channels = frame.channels;
                    slot
                }
                None => {
                    self.speakers.push(BufferedSpeaker {
                        user: frame.user.clone(),
                        session_id: frame.session_id,
                        channels: frame.channels,
                        pcm: Vec::new(),
                        offset: 0,
                    });
                    self.speakers.last_mut().expect("pushed speaker")
                }
            };
            if slot.offset >= slot.pcm.len() {
                slot.pcm.clear();
                slot.offset = 0;
            }
            slot.pcm.extend_from_slice(&frame.pcm_48khz);
        }
    }

    /// Emits at most one 10 ms interleaved chunk per speaker with buffered PCM.
    pub(super) fn take_10ms(&mut self, out: &mut Vec<SpeakerAudioFrame>) {
        out.clear();
        for slot in &mut self.speakers {
            let ch = usize::from(slot.channels.max(1));
            let remaining = slot.pcm.len().saturating_sub(slot.offset) / ch;
            if remaining == 0 {
                continue;
            }
            let frames = remaining.min(INTERNAL_FRAME_SAMPLES_MONO);
            let start = slot.offset;
            let end = start + frames * ch;
            out.push(SpeakerAudioFrame {
                user: slot.user.clone(),
                session_id: slot.session_id,
                pcm_48khz: slot.pcm[start..end].to_vec(),
                channels: slot.channels,
            });
            slot.offset = end;
            if slot.offset >= slot.pcm.len() {
                slot.pcm.clear();
                slot.offset = 0;
            }
        }
        self.speakers.retain(|s| !s.pcm.is_empty());
    }
}
