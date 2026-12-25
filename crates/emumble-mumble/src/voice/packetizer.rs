use bytes::Bytes;
use mumble_client_protocol::voice::{OutgoingAudio, VOICE_TARGET_MAX};

use super::error::VoiceError;

/// Tracks outbound voice sequence stride (`frame_ms / 10`), target (`0` normal,
/// `1..=30` whisper), and end-of-transmission `is_last` terminator emission.
#[derive(Clone, Debug)]
pub struct OutboundPacketizer {
    seq: u64,
    frames_per_packet: u8,
    target: u8,
    positional: Option<[f32; 3]>,
    in_transmission: bool,
}

impl OutboundPacketizer {
    /// Creates a packetizer for `10` ms (`frames = 1`) or `20` ms (`frames = 2`) frames.
    pub fn new(frame_ms: u16) -> Result<Self, VoiceError> {
        let frames_per_packet = validate_frame_ms(frame_ms)?;
        Ok(Self {
            seq: 0,
            frames_per_packet,
            target: 0,
            positional: None,
            in_transmission: false,
        })
    }

    /// Updates frame duration (`10` or `20` ms) and adjusts the sequence stride.
    pub fn set_frame_ms(&mut self, frame_ms: u16) -> Result<(), VoiceError> {
        self.frames_per_packet = validate_frame_ms(frame_ms)?;
        Ok(())
    }

    /// Sets the active voice target (`0` = normal channel, `1..=30` = whisper/shout).
    pub fn set_target(&mut self, target: u8) -> Result<(), VoiceError> {
        if target > VOICE_TARGET_MAX {
            return Err(VoiceError::Packetizer(format!(
                "voice target {target} exceeds maximum {VOICE_TARGET_MAX}"
            )));
        }
        self.target = target;
        Ok(())
    }

    pub fn target(&self) -> u8 {
        self.target
    }

    pub fn set_positional(&mut self, positional: Option<[f32; 3]>) {
        self.positional = positional;
    }

    pub fn next_seq(&self) -> u64 {
        self.seq
    }

    pub fn frames_per_packet(&self) -> u8 {
        self.frames_per_packet
    }

    pub fn is_transmitting(&self) -> bool {
        self.in_transmission
    }

    /// Wraps an encoded Opus payload into an [`OutgoingAudio`] packet and advances `seq`
    /// by `frames_per_packet` (with modular `u64` wrapping).
    pub fn packetize(&mut self, payload: Bytes, is_last: bool) -> OutgoingAudio {
        let packet = OutgoingAudio {
            payload,
            frames: self.frames_per_packet,
            is_last,
            target: self.target,
            positional: self.positional,
        };
        self.seq = self.seq.wrapping_add(u64::from(self.frames_per_packet));
        self.in_transmission = !is_last;
        packet
    }

    /// Emits an empty `is_last = true` terminator packet if currently transmitting.
    pub fn finish_transmission(&mut self) -> Option<OutgoingAudio> {
        if !self.in_transmission {
            return None;
        }
        Some(self.packetize(Bytes::new(), true))
    }
}

fn validate_frame_ms(frame_ms: u16) -> Result<u8, VoiceError> {
    match frame_ms {
        10 => Ok(1),
        20 => Ok(2),
        other => Err(VoiceError::InvalidConfig(format!(
            "unsupported Opus frame duration {other} ms (expected 10 or 20)"
        ))),
    }
}
