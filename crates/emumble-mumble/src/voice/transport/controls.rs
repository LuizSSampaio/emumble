use std::sync::atomic::Ordering;

use emumble_core::config::audio::AudioSettings;
use emumble_core::events::VoiceLinkMetrics;
use mumble_client_protocol::voice::VOICE_TARGET_MAX;

use super::LiveVoicePipeline;
use crate::voice::error::VoiceError;
use crate::voice::failover::link_stats_to_metrics;

impl LiveVoicePipeline {
    pub fn set_self_mute(&self, muted: bool) {
        self.self_mute.store(muted, Ordering::Release);
        if muted {
            self.emit_terminator_if_transmitting();
        }
    }

    pub fn set_self_deaf(&self, deaf: bool) {
        self.self_deaf.store(deaf, Ordering::Release);
        if deaf {
            self.emit_terminator_if_transmitting();
        }
    }

    pub fn self_mute(&self) -> bool {
        self.self_mute.load(Ordering::Acquire)
    }

    pub fn self_deaf(&self) -> bool {
        self.self_deaf.load(Ordering::Acquire)
    }

    pub fn set_active_target(&self, target: u8) {
        let clamped = if target > VOICE_TARGET_MAX {
            tracing::warn!(
                target,
                max = VOICE_TARGET_MAX,
                "clamping invalid voice target"
            );
            VOICE_TARGET_MAX
        } else {
            target
        };
        let _ = self
            .tx
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .packetizer
            .set_target(clamped);
    }

    pub fn active_target(&self) -> u8 {
        self.tx
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .packetizer
            .target()
    }

    pub fn set_jitter_target_ms(&self, target_ms: u16) {
        self.rx
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .set_target_latency_ms(target_ms);
    }

    pub fn update_server_max_bandwidth(&self, max_bandwidth: Option<u32>) {
        let mut tx = self.tx.lock().unwrap_or_else(|p| p.into_inner());
        tx.server_max_bandwidth = max_bandwidth;
        if let Err(err) = tx.encoder.set_server_max_bandwidth(max_bandwidth) {
            tracing::warn!(error = %err, "failed to update Opus server_max_bandwidth");
        }
    }

    pub fn apply_audio_settings(&self, settings: &AudioSettings) -> Result<(), VoiceError> {
        settings
            .validate()
            .map_err(|e| VoiceError::InvalidConfig(e.to_string()))?;
        {
            let mut tx = self.tx.lock().unwrap_or_else(|p| p.into_inner());
            let max_bw = tx.server_max_bandwidth;
            tx.configured_bitrate_bps = settings.opus_bitrate_bps;
            tx.encoder.reconfigure(
                settings.opus_frame_ms,
                settings.opus_bitrate_bps,
                settings.opus_vbr,
                max_bw,
            )?;
            tx.packetizer.set_frame_ms(settings.opus_frame_ms)?;
        }
        self.rx
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .set_default_frame_ms(settings.opus_frame_ms);
        Ok(())
    }

    pub fn effective_bitrate_bps(&self) -> u32 {
        self.tx
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .encoder
            .effective_bitrate_bps()
    }

    pub fn metrics(&self) -> VoiceLinkMetrics {
        if let Some(transport) = self
            .transport
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
        {
            let mapped = link_stats_to_metrics(&transport.stats());
            *self.metrics_cache.lock().unwrap_or_else(|p| p.into_inner()) = mapped.clone();
            return mapped;
        }
        self.metrics_cache
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }
}
