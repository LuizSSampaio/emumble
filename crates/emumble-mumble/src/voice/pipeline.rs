//! Live Mumble voice transport pipeline coordinating Opus TX, jitter RX, and failover metrics.

use std::fmt;
use std::net::SocketAddr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use bytes::Bytes;
use emumble_core::config::audio::{AudioSettings, DEFAULT_OPUS_BITRATE_BPS, DEFAULT_OPUS_FRAME_MS};
use emumble_core::events::{VoiceLinkMetrics, VoiceTransportKind};
use emumble_core::lock_unpoisoned;
use mumble_client_protocol::client::Handle;
use mumble_client_protocol::state::CryptSetup;
use mumble_client_protocol::voice::{
    OutgoingAudio, VOICE_TARGET_MAX, VoiceEvent, VoicePacket, VoiceTransport,
};
use tokio::sync::mpsc;

use super::codec::{OpusVoiceChannels, OpusVoiceEncoder};
use super::jitter::{DEFAULT_JITTER_LATENCY_MS, JitterBufferPool, JitterConfig, SpeakerPcmFrame};
use super::packetizer::OutboundPacketizer;
use super::{VoiceError, link_stats_to_metrics, transport_to_kind};

/// Configuration for [`LiveVoicePipeline`].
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

struct TxPipeline {
    encoder: OpusVoiceEncoder,
    packetizer: OutboundPacketizer,
    server_max_bandwidth: Option<u32>,
    encode_scratch: Vec<u8>,
}

fn initial_voice_metrics() -> VoiceLinkMetrics {
    VoiceLinkMetrics {
        transport: VoiceTransportKind::TcpTunnel,
        rtt_ms: None,
        packets_good: 0,
        packets_late: 0,
        packets_lost: 0,
        resync_count: 0,
    }
}

/// Coordinates Mumble `VoiceTransport` (OCB2-AES128 UDP + `UDPTunnel` failover),
/// outbound Opus encoding/packetization, and per-speaker adaptive jitter decoding.
pub struct LiveVoicePipeline {
    tx: Mutex<TxPipeline>,
    rx: Mutex<JitterBufferPool>,
    transport: Mutex<Option<VoiceTransport>>,
    outgoing_tap: Mutex<Option<mpsc::UnboundedSender<OutgoingAudio>>>,
    metrics_cache: Mutex<VoiceLinkMetrics>,
    self_mute: AtomicBool,
    self_deaf: AtomicBool,
}

impl fmt::Debug for LiveVoicePipeline {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let has_transport = lock_unpoisoned(&self.transport).is_some();
        f.debug_struct("LiveVoicePipeline")
            .field("has_transport", &has_transport)
            .field("ocb2_keys", &"[REDACTED]")
            .field("self_mute", &self.self_mute.load(Ordering::Relaxed))
            .field("self_deaf", &self.self_deaf.load(Ordering::Relaxed))
            .finish_non_exhaustive()
    }
}

impl LiveVoicePipeline {
    /// Creates a new voice pipeline without an attached network transport yet.
    pub fn new(config: VoicePipelineConfig) -> Result<Self, VoiceError> {
        let encoder = OpusVoiceEncoder::new(
            config.opus_frame_ms,
            config.opus_bitrate_bps,
            config.opus_vbr,
            config.server_max_bandwidth,
        )?;
        let packetizer = OutboundPacketizer::new(config.opus_frame_ms)?;
        let jitter_cfg = JitterConfig {
            target_latency_ms: config.jitter_target_ms,
            default_frame_ms: config.opus_frame_ms,
            ..JitterConfig::default()
        };
        let rx = JitterBufferPool::new(config.output_channels, jitter_cfg);
        Ok(Self {
            tx: Mutex::new(TxPipeline {
                encoder,
                packetizer,
                server_max_bandwidth: config.server_max_bandwidth,
                encode_scratch: Vec::new(),
            }),
            rx: Mutex::new(rx),
            transport: Mutex::new(None),
            outgoing_tap: Mutex::new(None),
            metrics_cache: Mutex::new(initial_voice_metrics()),
            self_mute: AtomicBool::new(false),
            self_deaf: AtomicBool::new(false),
        })
    }

    /// Installs an optional sink receiving every [`OutgoingAudio`] packet (for tests).
    pub fn set_outgoing_tap(&self, tap: Option<mpsc::UnboundedSender<OutgoingAudio>>) {
        *lock_unpoisoned(&self.outgoing_tap) = tap;
    }

    /// Starts `mumble_client_protocol::voice::VoiceTransport` and attaches it.
    pub async fn start_transport(
        &self,
        handle: Handle,
        server: SocketAddr,
    ) -> Result<mpsc::UnboundedReceiver<VoiceEvent>, VoiceError> {
        let (transport, events) = VoiceTransport::start(handle, server).await?;
        self.attach_transport(transport);
        Ok(events)
    }

    /// Attaches an already-started `VoiceTransport`.
    pub fn attach_transport(&self, transport: VoiceTransport) {
        let stats = transport.stats();
        *lock_unpoisoned(&self.metrics_cache) = link_stats_to_metrics(&stats);
        *lock_unpoisoned(&self.transport) = Some(transport);
    }

    /// Detaches any active `VoiceTransport`, finishes any active TX talkspurt, and clears
    /// stale RX speaker decoders and cached link metrics.
    pub fn detach_transport(&self) {
        self.emit_terminator_if_transmitting();
        *lock_unpoisoned(&self.transport) = None;
        lock_unpoisoned(&self.rx).clear();
        *lock_unpoisoned(&self.metrics_cache) = initial_voice_metrics();
    }

    /// Forwards `Event::CryptSetup` into the attached `VoiceTransport`.
    pub fn on_crypt_setup(&self, setup: CryptSetup) {
        if let Some(transport) = lock_unpoisoned(&self.transport).as_ref() {
            transport.on_crypt_setup(setup);
        }
    }

    /// Forwards `Event::UdpTunnel` into the attached `VoiceTransport`.
    pub fn on_tunnel(&self, packet: Bytes) {
        if let Some(transport) = lock_unpoisoned(&self.transport).as_ref() {
            transport.on_tunnel(packet);
        }
    }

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
        let _ = lock_unpoisoned(&self.tx).packetizer.set_target(clamped);
    }

    pub fn active_target(&self) -> u8 {
        lock_unpoisoned(&self.tx).packetizer.target()
    }

    pub fn set_jitter_target_ms(&self, target_ms: u16) {
        lock_unpoisoned(&self.rx).set_target_latency_ms(target_ms);
    }

    pub fn update_server_max_bandwidth(&self, max_bandwidth: Option<u32>) {
        let mut tx = lock_unpoisoned(&self.tx);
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
            let mut tx = lock_unpoisoned(&self.tx);
            let max_bw = tx.server_max_bandwidth;
            tx.encoder.reconfigure(
                settings.opus_frame_ms,
                settings.opus_bitrate_bps,
                settings.opus_vbr,
                max_bw,
            )?;
            tx.packetizer.set_frame_ms(settings.opus_frame_ms)?;
        }
        lock_unpoisoned(&self.rx).set_default_frame_ms(settings.opus_frame_ms);
        Ok(())
    }

    pub fn effective_bitrate_bps(&self) -> u32 {
        lock_unpoisoned(&self.tx).encoder.effective_bitrate_bps()
    }

    pub fn metrics(&self) -> VoiceLinkMetrics {
        if let Some(transport) = lock_unpoisoned(&self.transport).as_ref() {
            let mapped = link_stats_to_metrics(&transport.stats());
            *lock_unpoisoned(&self.metrics_cache) = mapped.clone();
            return mapped;
        }
        lock_unpoisoned(&self.metrics_cache).clone()
    }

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
                let mut cache = lock_unpoisoned(&self.metrics_cache);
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
        lock_unpoisoned(&self.rx).push(packet, now)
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
            let mut tx = lock_unpoisoned(&self.tx);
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
        let mut rx = lock_unpoisoned(&self.rx);
        if self.self_deaf.load(Ordering::Acquire) {
            out.clear();
            return rx.drain_deaf();
        }
        rx.pull(out, now)
    }

    pub fn remove_speaker(&self, session_id: u32) -> bool {
        lock_unpoisoned(&self.rx).remove_speaker(session_id)
    }

    fn emit_terminator_if_transmitting(&self) {
        let term = lock_unpoisoned(&self.tx).packetizer.finish_transmission();
        if let Some(pkt) = term {
            self.dispatch_outgoing(pkt);
        }
    }

    fn dispatch_outgoing(&self, packet: OutgoingAudio) {
        if let Some(tap) = lock_unpoisoned(&self.outgoing_tap).as_ref() {
            let _ = tap.send(packet.clone());
        }
        if let Some(transport) = lock_unpoisoned(&self.transport).as_ref() {
            transport.send_audio(packet);
        }
    }
}
