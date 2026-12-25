//! Mumble OCB2-AES128 UDP/TCP voice transport, Opus codec, packetizer, and jitter buffer.

mod error;
pub mod failover;
pub mod jitter;
pub mod opus_codec;
pub mod packetizer;
pub mod transport;

#[cfg(test)]
mod tests;

pub use error::VoiceError;
pub use failover::{
    VOICE_PACKET_OVERHEAD_BYTES, effective_opus_bitrate_bps, link_stats_to_metrics,
    link_stats_to_udp_ping, transport_to_kind,
};
pub use jitter::{
    DEFAULT_INACTIVITY_TIMEOUT, DEFAULT_JITTER_LATENCY_MS, DEFAULT_MAX_PLC_FRAMES,
    JitterBufferPool, JitterConfig, MAX_JITTER_LATENCY_MS, MIN_JITTER_LATENCY_MS,
    SpeakerJitterBuffer, SpeakerPcmFrame,
};
pub use opus_codec::{
    OPUS_SAMPLE_RATE_HZ, OpusVoiceChannels, OpusVoiceDecoder, OpusVoiceEncoder, SAMPLES_PER_10MS,
    SAMPLES_PER_20MS,
};
pub use packetizer::OutboundPacketizer;
pub use transport::{LiveVoicePipeline, VoicePipelineConfig};
