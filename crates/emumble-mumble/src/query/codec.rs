//! Wire-format encoders and decoders for Mumble legacy and protobuf UDP server pings.

use mumble_client_protocol::{MumbleVersion, udp_proto};
use prost::Message;

use crate::traits::ServerPingInfo;

/// Fixed byte length of a legacy Mumble UDP extended ping query.
pub const LEGACY_PING_QUERY_LEN: usize = 12;

/// Fixed byte length of a legacy Mumble UDP extended ping response.
pub const LEGACY_PING_RESPONSE_LEN: usize = 24;

/// Leading packet type byte for Mumble 1.5+ protobuf UDP ping packets.
pub const PROTO_PING_HEADER: u8 = 1;

/// Encodes a 12-byte legacy Mumble UDP ping query (`[0, 0, 0, 0] || echo_be`).
pub fn encode_legacy_ping(echo: u64) -> [u8; LEGACY_PING_QUERY_LEN] {
    let mut out = [0u8; LEGACY_PING_QUERY_LEN];
    out[4..12].copy_from_slice(&echo.to_be_bytes());
    out
}

/// Encodes a Mumble 1.5+ protobuf UDP ping query requesting extended server info.
pub fn encode_proto_ping(echo: u64) -> Vec<u8> {
    let msg = udp_proto::Ping {
        timestamp: echo,
        request_extended_information: true,
        ..Default::default()
    };
    let mut out = Vec::with_capacity(1 + msg.encoded_len());
    out.push(PROTO_PING_HEADER);
    msg.encode(&mut out).ok();
    out
}

/// Decodes either a legacy 24-byte or Mumble 1.5+ protobuf UDP ping response matching `expected_echo`.
///
/// Returns `None` if the packet is malformed, does not match `expected_echo`, or omits server
/// version metadata (e.g., plain connectivity ping without extended information).
pub fn decode_ping_response(
    data: &[u8],
    expected_echo: u64,
    rtt_ms: u32,
) -> Option<ServerPingInfo> {
    if data.len() == LEGACY_PING_RESPONSE_LEN
        && let Some(info) = decode_legacy_response(data, expected_echo, rtt_ms)
    {
        return Some(info);
    }
    decode_proto_response(data, expected_echo, rtt_ms)
}

fn decode_legacy_response(data: &[u8], expected_echo: u64, rtt_ms: u32) -> Option<ServerPingInfo> {
    let word = |offset: usize| -> Option<u32> {
        let bytes: [u8; 4] = data.get(offset..offset + 4)?.try_into().ok()?;
        Some(u32::from_be_bytes(bytes))
    };

    let echo_bytes: [u8; 8] = data.get(4..12)?.try_into().ok()?;
    let echo = u64::from_be_bytes(echo_bytes);
    if echo != expected_echo {
        return None;
    }

    let version_v1 = word(0)?;
    let version = MumbleVersion::from_v1(version_v1);
    if version == MumbleVersion::new(0, 0, 0) {
        return None;
    }

    Some(ServerPingInfo {
        version: version.to_string(),
        users: word(12)?,
        max_users: word(16)?,
        allowed_bandwidth: word(20)?,
        rtt_ms,
    })
}

fn decode_proto_response(data: &[u8], expected_echo: u64, rtt_ms: u32) -> Option<ServerPingInfo> {
    let (&header, body) = data.split_first()?;
    if header != PROTO_PING_HEADER {
        return None;
    }
    let msg = udp_proto::Ping::decode(body).ok()?;
    if msg.timestamp != expected_echo || msg.server_version_v2 == 0 {
        return None;
    }
    let version = MumbleVersion::from_v2(msg.server_version_v2);
    Some(ServerPingInfo {
        version: version.to_string(),
        users: msg.user_count,
        max_users: msg.max_user_count,
        allowed_bandwidth: msg.max_bandwidth_per_user,
        rtt_ms,
    })
}
