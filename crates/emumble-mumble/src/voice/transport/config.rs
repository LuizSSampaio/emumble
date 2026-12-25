use emumble_core::config::audio::{AudioSettings, DEFAULT_OPUS_BITRATE_BPS, DEFAULT_OPUS_FRAME_MS};

use super::super::jitter::DEFAULT_JITTER_LATENCY_MS;
use super::super::opus_codec::OpusVoiceChannels;

/// Configuration for [`super::LiveVoicePipeline`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoicePipelineConfig {
    pub opus_frame_ms: u16,
    pub opus_bitrate_bps: u32,
    pub opus_vbr: bool,
    pub server_max_bandwidth: Option<u32>,
    pub jitter_target_ms: u16,
    pub output_channels: OpusVoiceChannels,
}

impl Default for VoicePipelineConfig {
    fn default() -> Self {
        Self {
            opus_frame_ms: DEFAULT_OPUS_FRAME_MS,
            opus_bitrate_bps: DEFAULT_OPUS_BITRATE_BPS,
            opus_vbr: true,
            server_max_bandwidth: None,
            jitter_target_ms: DEFAULT_JITTER_LATENCY_MS,
            output_channels: OpusVoiceChannels::Mono,
        }
    }
}

impl VoicePipelineConfig {
    pub fn from_audio_settings(
        settings: &AudioSettings,
        server_max_bandwidth: Option<u32>,
    ) -> Self {
        Self {
            opus_frame_ms: settings.opus_frame_ms,
            opus_bitrate_bps: settings.opus_bitrate_bps,
            opus_vbr: settings.opus_vbr,
            server_max_bandwidth,
            jitter_target_ms: DEFAULT_JITTER_LATENCY_MS,
            output_channels: OpusVoiceChannels::Mono,
        }
    }
}
