mod config;
mod controls;
mod io;

use std::fmt;
use std::net::SocketAddr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use bytes::Bytes;
use emumble_core::events::{VoiceLinkMetrics, VoiceTransportKind};
use mumble_client_protocol::client::Handle;
use mumble_client_protocol::state::CryptSetup;
use mumble_client_protocol::voice::{OutgoingAudio, VoiceEvent, VoiceTransport};
use tokio::sync::mpsc;

pub use config::VoicePipelineConfig;

use super::error::VoiceError;
use super::failover::link_stats_to_metrics;
use super::jitter::{JitterBufferPool, JitterConfig};
use super::opus_codec::OpusVoiceEncoder;
use super::packetizer::OutboundPacketizer;

pub(super) struct TxPipeline {
    pub encoder: OpusVoiceEncoder,
    pub packetizer: OutboundPacketizer,
    pub configured_bitrate_bps: u32,
    pub server_max_bandwidth: Option<u32>,
    pub encode_scratch: Vec<u8>,
}

/// Coordinates Mumble `VoiceTransport` (OCB2-AES128 UDP + `UDPTunnel` failover),
/// outbound Opus encoding/packetization, and per-speaker adaptive jitter decoding.
pub struct LiveVoicePipeline {
    pub(super) tx: Mutex<TxPipeline>,
    pub(super) rx: Mutex<JitterBufferPool>,
    pub(super) transport: Mutex<Option<VoiceTransport>>,
    pub(super) outgoing_tap: Mutex<Option<mpsc::UnboundedSender<OutgoingAudio>>>,
    pub(super) metrics_cache: Mutex<VoiceLinkMetrics>,
    pub(super) self_mute: AtomicBool,
    pub(super) self_deaf: AtomicBool,
}

impl fmt::Debug for LiveVoicePipeline {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let has_transport = self
            .transport
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .is_some();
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
        let initial_metrics = VoiceLinkMetrics {
            transport: VoiceTransportKind::TcpTunnel,
            rtt_ms: None,
            packets_good: 0,
            packets_late: 0,
            packets_lost: 0,
            resync_count: 0,
        };
        Ok(Self {
            tx: Mutex::new(TxPipeline {
                encoder,
                packetizer,
                configured_bitrate_bps: config.opus_bitrate_bps,
                server_max_bandwidth: config.server_max_bandwidth,
                encode_scratch: Vec::new(),
            }),
            rx: Mutex::new(rx),
            transport: Mutex::new(None),
            outgoing_tap: Mutex::new(None),
            metrics_cache: Mutex::new(initial_metrics),
            self_mute: AtomicBool::new(false),
            self_deaf: AtomicBool::new(false),
        })
    }

    /// Installs an optional sink receiving every [`OutgoingAudio`] packet (for tests).
    pub fn set_outgoing_tap(&self, tap: Option<mpsc::UnboundedSender<OutgoingAudio>>) {
        *self.outgoing_tap.lock().unwrap_or_else(|p| p.into_inner()) = tap;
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
        *self.metrics_cache.lock().unwrap_or_else(|p| p.into_inner()) =
            link_stats_to_metrics(&stats);
        *self.transport.lock().unwrap_or_else(|p| p.into_inner()) = Some(transport);
    }

    /// Detaches any active `VoiceTransport` and finishes any active TX talkspurt.
    pub fn detach_transport(&self) {
        self.emit_terminator_if_transmitting();
        *self.transport.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }

    /// Forwards `Event::CryptSetup` into the attached `VoiceTransport`.
    pub fn on_crypt_setup(&self, setup: CryptSetup) {
        if let Some(transport) = self
            .transport
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
        {
            transport.on_crypt_setup(setup);
        }
    }

    /// Forwards `Event::UdpTunnel` into the attached `VoiceTransport`.
    pub fn on_tunnel(&self, packet: Bytes) {
        if let Some(transport) = self
            .transport
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
        {
            transport.on_tunnel(packet);
        }
    }

    pub(super) fn emit_terminator_if_transmitting(&self) {
        let term = self
            .tx
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .packetizer
            .finish_transmission();
        if let Some(pkt) = term {
            self.dispatch_outgoing(pkt);
        }
    }

    pub(super) fn dispatch_outgoing(&self, packet: OutgoingAudio) {
        if let Some(tap) = self
            .outgoing_tap
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
        {
            let _ = tap.send(packet.clone());
        }
        if let Some(transport) = self
            .transport
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
        {
            transport.send_audio(packet);
        }
    }
}
