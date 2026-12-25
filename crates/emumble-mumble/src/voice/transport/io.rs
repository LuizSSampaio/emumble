use std::sync::atomic::Ordering;
use std::time::Instant;

use bytes::Bytes;
use emumble_core::events::VoiceTransportKind;
use mumble_client_protocol::voice::{VoiceEvent, VoicePacket};

use super::{LiveVoicePipeline, TxPipeline};
use crate::voice::error::VoiceError;
use crate::voice::failover::transport_to_kind;
use crate::voice::jitter::SpeakerPcmFrame;

impl LiveVoicePipeline {
    /// Processes a [`VoiceEvent`] from `VoiceTransport`, routing packets into the
    /// jitter buffer and returning transport kind changes.
    pub fn ingest_voice_event(
        &self,
        event: VoiceEvent,
        now: Instant,
    ) -> Result<Option<VoiceTransportKind>, VoiceError> {
        match event {
            VoiceEvent::Packet(packet) => {
                self.ingest_voice_packet(packet, now)?;
                Ok(None)
            }
            VoiceEvent::TransportChanged(t) => {
                let kind = transport_to_kind(t);
                let mut cache = self.metrics_cache.lock().unwrap_or_else(|p| p.into_inner());
                cache.transport = kind;
                if kind == VoiceTransportKind::TcpTunnel {
                    cache.rtt_ms = None;
                }
                Ok(Some(kind))
            }
        }
    }

    /// Inserts a decoded wire [`VoicePacket`] directly into the jitter buffer pool.
    pub fn ingest_voice_packet(&self, packet: VoicePacket, now: Instant) -> Result<(), VoiceError> {
        if self.self_deaf.load(Ordering::Acquire) {
            return Ok(());
        }
        self.rx
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(packet, now)
    }

    /// Encodes captured 48 kHz mono PCM and sends it when `speaking && !self_mute && !self_deaf`.
    /// Suppresses TX and emits an `is_last` terminator when muted, deafened, or `speaking == false`.
    pub fn push_capture_pcm(
        &self,
        pcm_48khz_mono: &[f32],
        speaking: bool,
    ) -> Result<(), VoiceError> {
        let suppressed =
            self.self_mute.load(Ordering::Acquire) || self.self_deaf.load(Ordering::Acquire);
        let mut packets_to_send = Vec::new();
        {
            let mut tx = self.tx.lock().unwrap_or_else(|p| p.into_inner());
            if suppressed || !speaking {
                if let Some(term) = tx.packetizer.finish_transmission() {
                    packets_to_send.push(term);
                }
            } else {
                let frame_samples = tx.encoder.frame_samples();
                if pcm_48khz_mono.is_empty() || !pcm_48khz_mono.len().is_multiple_of(frame_samples)
                {
                    return Err(VoiceError::InvalidConfig(format!(
                        "capture PCM length {} must be a positive multiple of {frame_samples}",
                        pcm_48khz_mono.len()
                    )));
                }
                let TxPipeline {
                    encoder,
                    packetizer,
                    encode_scratch,
                    ..
                } = &mut *tx;
                for chunk in pcm_48khz_mono.chunks_exact(frame_samples) {
                    encoder.encode_frame(chunk, encode_scratch)?;
                    let payload = Bytes::copy_from_slice(encode_scratch);
                    packets_to_send.push(packetizer.packetize(payload, false));
                }
            }
        }
        for pkt in packets_to_send {
            self.dispatch_outgoing(pkt);
        }
        Ok(())
    }

    /// Pulls decoded playback frames into `out`, returning `(session, speaking)` transitions.
    /// When `self_deaf == true`, drains inbound buffers and outputs silence.
    pub fn pull_playback_pcm(
        &self,
        out: &mut Vec<SpeakerPcmFrame>,
        now: Instant,
    ) -> Vec<(u32, bool)> {
        let mut rx = self.rx.lock().unwrap_or_else(|p| p.into_inner());
        if self.self_deaf.load(Ordering::Acquire) {
            out.clear();
            return rx.drain_deaf();
        }
        rx.pull(out, now)
    }

    pub fn remove_speaker(&self, session_id: u32) -> bool {
        self.rx
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove_speaker(session_id)
    }
}
