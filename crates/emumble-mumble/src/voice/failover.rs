use emumble_core::config::audio::{MAX_OPUS_BITRATE_BPS, MIN_OPUS_BITRATE_BPS};
use emumble_core::events::{VoiceLinkMetrics, VoiceTransportKind};
use mumble_client_protocol::UdpPing;
use mumble_client_protocol::voice::{LinkStats, Transport};

/// Estimated IP/UDP/OCB2/Mumble framing overhead per voice packet in bytes.
pub const VOICE_PACKET_OVERHEAD_BYTES: u64 = 72;

/// Maps `mumble-client-protocol`'s [`Transport`] to [`VoiceTransportKind`].
pub fn transport_to_kind(transport: Transport) -> VoiceTransportKind {
    match transport {
        Transport::Udp => VoiceTransportKind::Udp,
        Transport::Tcp => VoiceTransportKind::TcpTunnel,
    }
}

/// Converts [`LinkStats`] from `VoiceTransport` into [`VoiceLinkMetrics`].
pub fn link_stats_to_metrics(stats: &LinkStats) -> VoiceLinkMetrics {
    VoiceLinkMetrics {
        transport: transport_to_kind(stats.transport),
        rtt_ms: stats
            .rtt
            .map(|d| u32::try_from(d.as_millis()).unwrap_or(u32::MAX)),
        packets_good: stats.crypt.good,
        packets_late: stats.crypt.late,
        packets_lost: stats.crypt.lost,
        resync_count: u64::from(stats.crypt.resync),
    }
}

/// Extracts [`UdpPing`] for `Handle::report_voice_link` when UDP RTT is available.
pub fn link_stats_to_udp_ping(stats: &LinkStats) -> Option<UdpPing> {
    if stats.transport != Transport::Udp {
        return None;
    }
    stats.rtt.map(|rtt| UdpPing {
        avg_ms: rtt.as_secs_f32() * 1000.0,
        packets: stats.crypt.good,
    })
}

/// Computes the effective Opus bitrate in bps after accounting for server `max_bandwidth`
/// and per-packet framing overhead (`~72 B/pkt * (1000 / frame_ms) * 8`), clamped to
/// `[6_000, min(configured_bps, 192_000)]`.
pub fn effective_opus_bitrate_bps(
    configured_bps: u32,
    server_max_bandwidth: Option<u32>,
    frame_ms: u16,
) -> u32 {
    let upper = configured_bps.clamp(MIN_OPUS_BITRATE_BPS, MAX_OPUS_BITRATE_BPS);
    let Some(max_bw) = server_max_bandwidth else {
        return upper;
    };
    let effective_frame_ms = u64::from(frame_ms.max(1));
    let packets_per_sec = 1_000 / effective_frame_ms;
    let overhead_bps = VOICE_PACKET_OVERHEAD_BYTES
        .saturating_mul(packets_per_sec)
        .saturating_mul(8);
    let available = u64::from(max_bw).saturating_sub(overhead_bps);
    let available_u32 = u32::try_from(available).unwrap_or(u32::MAX);
    available_u32.clamp(MIN_OPUS_BITRATE_BPS, upper)
}
