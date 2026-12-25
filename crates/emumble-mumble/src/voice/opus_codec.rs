use std::fmt;

use mumble_client_protocol::voice::MAX_VOICE_PAYLOAD;
use opus::{Application, Bitrate, Channels, Decoder, Encoder, Signal};

use super::error::VoiceError;
use super::failover::effective_opus_bitrate_bps;

/// Standard Mumble Opus sample rate (48 kHz).
pub const OPUS_SAMPLE_RATE_HZ: u32 = 48_000;
/// Samples per channel in a 10 ms frame at 48 kHz.
pub const SAMPLES_PER_10MS: usize = 480;
/// Samples per channel in a 20 ms frame at 48 kHz.
pub const SAMPLES_PER_20MS: usize = 960;
/// Maximum Opus packet duration is 120 ms (5760 samples/ch at 48 kHz).
const MAX_OPUS_FRAME_SAMPLES: usize = 5_760;

/// Channel configuration for Opus decoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpusVoiceChannels {
    Mono = 1,
    Stereo = 2,
}

impl OpusVoiceChannels {
    pub fn count(self) -> usize {
        self as usize
    }

    fn to_opus(self) -> Channels {
        match self {
            Self::Mono => Channels::Mono,
            Self::Stereo => Channels::Stereo,
        }
    }
}

/// 48 kHz mono/stereo Opus decoder with Packet Loss Concealment (PLC).
pub struct OpusVoiceDecoder {
    decoder: Decoder,
    channels: OpusVoiceChannels,
}

impl fmt::Debug for OpusVoiceDecoder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpusVoiceDecoder")
            .field("sample_rate_hz", &OPUS_SAMPLE_RATE_HZ)
            .field("channels", &self.channels)
            .finish()
    }
}

impl OpusVoiceDecoder {
    /// Creates a new 48 kHz Opus decoder for the requested channel layout.
    pub fn new(channels: OpusVoiceChannels) -> Result<Self, VoiceError> {
        let decoder = Decoder::new(OPUS_SAMPLE_RATE_HZ, channels.to_opus())?;
        Ok(Self { decoder, channels })
    }

    pub fn channels(&self) -> OpusVoiceChannels {
        self.channels
    }

    /// Decodes a single Opus packet into `out_pcm` (interleaved `f32` at 48 kHz).
    /// Returns the number of samples *per channel* decoded.
    pub fn decode_packet(
        &mut self,
        payload: &[u8],
        out_pcm: &mut Vec<f32>,
    ) -> Result<usize, VoiceError> {
        if payload.is_empty() {
            return Err(VoiceError::InvalidConfig(
                "cannot decode empty Opus packet; use decode_plc for missing frames".to_owned(),
            ));
        }
        let ch = self.channels.count();
        out_pcm.resize(MAX_OPUS_FRAME_SAMPLES * ch, 0.0);
        let decoded = self.decoder.decode_float(payload, out_pcm, false)?;
        out_pcm.truncate(decoded * ch);
        Ok(decoded)
    }

    /// Generates `frame_samples` (per channel) of Packet Loss Concealment audio.
    pub fn decode_plc(
        &mut self,
        frame_samples: usize,
        out_pcm: &mut Vec<f32>,
    ) -> Result<usize, VoiceError> {
        if frame_samples == 0 || frame_samples > MAX_OPUS_FRAME_SAMPLES {
            return Err(VoiceError::InvalidConfig(format!(
                "invalid PLC frame_samples {frame_samples}"
            )));
        }
        let ch = self.channels.count();
        out_pcm.resize(frame_samples * ch, 0.0);
        let decoded = self.decoder.decode_float(&[], out_pcm, false)?;
        out_pcm.truncate(decoded * ch);
        Ok(decoded)
    }

    /// Resets the decoder's internal predictor state.
    pub fn reset(&mut self) -> Result<(), VoiceError> {
        self.decoder.reset_state()?;
        Ok(())
    }
}

/// 48 kHz mono VoIP Opus encoder with configurable frame size (10/20 ms), VBR/CBR,
/// and bandwidth overhead clamping.
pub struct OpusVoiceEncoder {
    encoder: Encoder,
    frame_ms: u16,
    configured_bitrate_bps: u32,
    effective_bitrate_bps: u32,
    server_max_bandwidth: Option<u32>,
    opus_vbr: bool,
}

impl fmt::Debug for OpusVoiceEncoder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpusVoiceEncoder")
            .field("sample_rate_hz", &OPUS_SAMPLE_RATE_HZ)
            .field("frame_ms", &self.frame_ms)
            .field("configured_bitrate_bps", &self.configured_bitrate_bps)
            .field("effective_bitrate_bps", &self.effective_bitrate_bps)
            .field("server_max_bandwidth", &self.server_max_bandwidth)
            .field("opus_vbr", &self.opus_vbr)
            .finish()
    }
}

impl OpusVoiceEncoder {
    /// Creates a 48 kHz mono VoIP Opus encoder.
    pub fn new(
        frame_ms: u16,
        configured_bitrate_bps: u32,
        opus_vbr: bool,
        server_max_bandwidth: Option<u32>,
    ) -> Result<Self, VoiceError> {
        validate_frame_ms(frame_ms)?;
        let mut encoder = Encoder::new(OPUS_SAMPLE_RATE_HZ, Channels::Mono, Application::Voip)?;
        encoder.set_signal(Signal::Voice)?;
        let effective =
            effective_opus_bitrate_bps(configured_bitrate_bps, server_max_bandwidth, frame_ms);
        encoder.set_vbr(opus_vbr)?;
        encoder.set_bitrate(Bitrate::Bits(effective as i32))?;
        Ok(Self {
            encoder,
            frame_ms,
            configured_bitrate_bps,
            effective_bitrate_bps: effective,
            server_max_bandwidth,
            opus_vbr,
        })
    }

    pub fn frame_ms(&self) -> u16 {
        self.frame_ms
    }

    pub fn frame_samples(&self) -> usize {
        match self.frame_ms {
            10 => SAMPLES_PER_10MS,
            _ => SAMPLES_PER_20MS,
        }
    }

    pub fn configured_bitrate_bps(&self) -> u32 {
        self.configured_bitrate_bps
    }

    pub fn effective_bitrate_bps(&self) -> u32 {
        self.effective_bitrate_bps
    }

    pub fn opus_vbr(&self) -> bool {
        self.opus_vbr
    }

    /// Queries the live libopus VBR setting on the encoder.
    pub fn query_vbr(&mut self) -> Result<bool, VoiceError> {
        Ok(self.encoder.get_vbr()?)
    }

    /// Queries the live libopus bitrate setting on the encoder.
    pub fn query_bitrate_bps(&mut self) -> Result<u32, VoiceError> {
        match self.encoder.get_bitrate()? {
            Bitrate::Bits(b) if b > 0 => Ok(b as u32),
            _ => Ok(self.effective_bitrate_bps),
        }
    }

    /// Updates frame duration, configured bitrate, VBR mode, and server bandwidth cap.
    pub fn reconfigure(
        &mut self,
        frame_ms: u16,
        configured_bitrate_bps: u32,
        opus_vbr: bool,
        server_max_bandwidth: Option<u32>,
    ) -> Result<(), VoiceError> {
        validate_frame_ms(frame_ms)?;
        let effective =
            effective_opus_bitrate_bps(configured_bitrate_bps, server_max_bandwidth, frame_ms);
        self.encoder.set_vbr(opus_vbr)?;
        self.encoder.set_bitrate(Bitrate::Bits(effective as i32))?;
        self.frame_ms = frame_ms;
        self.configured_bitrate_bps = configured_bitrate_bps;
        self.effective_bitrate_bps = effective;
        self.server_max_bandwidth = server_max_bandwidth;
        self.opus_vbr = opus_vbr;
        Ok(())
    }

    /// Updates the server's `max_bandwidth` cap and re-clamps encoder bitrate.
    pub fn set_server_max_bandwidth(
        &mut self,
        server_max_bandwidth: Option<u32>,
    ) -> Result<u32, VoiceError> {
        self.reconfigure(
            self.frame_ms,
            self.configured_bitrate_bps,
            self.opus_vbr,
            server_max_bandwidth,
        )?;
        Ok(self.effective_bitrate_bps)
    }

    /// Encodes one 48 kHz mono PCM frame (`frame_samples()` samples) into `out_packet`.
    pub fn encode_frame(
        &mut self,
        pcm_48khz_mono: &[f32],
        out_packet: &mut Vec<u8>,
    ) -> Result<usize, VoiceError> {
        let expected = self.frame_samples();
        if pcm_48khz_mono.len() != expected {
            return Err(VoiceError::InvalidConfig(format!(
                "expected {expected} mono samples for {} ms frame, got {}",
                self.frame_ms,
                pcm_48khz_mono.len()
            )));
        }
        out_packet.resize(MAX_VOICE_PAYLOAD, 0);
        let written = self.encoder.encode_float(pcm_48khz_mono, out_packet)?;
        out_packet.truncate(written);
        Ok(written)
    }
}

fn validate_frame_ms(frame_ms: u16) -> Result<(), VoiceError> {
    if matches!(frame_ms, 10 | 20) {
        Ok(())
    } else {
        Err(VoiceError::InvalidConfig(format!(
            "unsupported Opus frame duration {frame_ms} ms (expected 10 or 20)"
        )))
    }
}
