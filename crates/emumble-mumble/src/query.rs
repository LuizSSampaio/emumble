//! UDP Mumble server ping query codec and multi-family probe client.

#[cfg(test)]
mod tests;

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, SocketAddrV6};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use emumble_core::error::EmumbleError;
use emumble_core::ids::ServerEndpointKey;
use mumble_client_protocol::{MumbleVersion, udp_proto};
use prost::Message;
use thiserror::Error;
use tokio::net::UdpSocket;

use crate::traits::{MumbleError, ServerPingInfo};

/// Fixed byte length of a legacy Mumble UDP extended ping query.
pub const LEGACY_PING_QUERY_LEN: usize = 12;

/// Fixed byte length of a legacy Mumble UDP extended ping response.
pub const LEGACY_PING_RESPONSE_LEN: usize = 24;

/// Leading packet type byte for Mumble 1.5+ protobuf UDP ping packets.
pub const PROTO_PING_HEADER: u8 = 1;

static ECHO_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Errors raised during Mumble UDP server ping queries.
#[derive(Debug, Error)]
pub enum QueryError {
    #[error("UDP ping timeout must be greater than zero")]
    InvalidTimeout,

    #[error("failed to resolve UDP endpoint {host}:{port}: {source}")]
    Resolve {
        host: String,
        port: u16,
        #[source]
        source: std::io::Error,
    },

    #[error("DNS lookup returned no socket addresses for {0}")]
    NoAddresses(ServerEndpointKey),

    #[error("UDP ping socket I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("UDP ping to {endpoint} timed out after {timeout:?}")]
    Timeout {
        endpoint: ServerEndpointKey,
        timeout: Duration,
    },
}

impl From<QueryError> for EmumbleError {
    fn from(err: QueryError) -> Self {
        Self::Protocol(err.to_string())
    }
}

impl From<QueryError> for MumbleError {
    fn from(err: QueryError) -> Self {
        Self::InvalidRequest(err.to_string())
    }
}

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

/// Sends protobuf and legacy UDP ping queries across resolved IPv4/IPv6 addresses of `endpoint`,
/// returning the first valid [`ServerPingInfo`] with measured round-trip time.
pub async fn ping_server_udp(
    endpoint: &ServerEndpointKey,
    timeout: Duration,
) -> Result<ServerPingInfo, QueryError> {
    if timeout.is_zero() {
        return Err(QueryError::InvalidTimeout);
    }

    let overall_deadline = Instant::now() + timeout;
    let addrs = resolve_addrs(endpoint, timeout).await?;
    let (proto_echo, legacy_echo) = next_echo_pair();
    let proto_pkt = encode_proto_ping(proto_echo);
    let legacy_pkt = encode_legacy_ping(legacy_echo);

    let mut last_io_err: Option<std::io::Error> = None;
    let total_addrs = addrs.len();

    for (idx, target) in addrs.into_iter().enumerate() {
        let Some(remaining) = overall_deadline.checked_duration_since(Instant::now()) else {
            return Err(QueryError::Timeout {
                endpoint: endpoint.clone(),
                timeout,
            });
        };
        if remaining.is_zero() {
            break;
        }
        let remaining_addrs = (total_addrs - idx) as u32;
        let addr_budget = (remaining / remaining_addrs)
            .max(Duration::from_millis(1))
            .min(remaining);

        match probe_single_addr(
            target,
            &proto_pkt,
            proto_echo,
            &legacy_pkt,
            legacy_echo,
            addr_budget,
        )
        .await
        {
            Ok(Some(info)) => return Ok(info),
            Ok(None) => continue,
            Err(err) => {
                last_io_err = Some(err);
            }
        }
    }

    if Instant::now() < overall_deadline
        && let Some(err) = last_io_err
    {
        return Err(QueryError::Io(err));
    }

    Err(QueryError::Timeout {
        endpoint: endpoint.clone(),
        timeout,
    })
}

async fn resolve_addrs(
    endpoint: &ServerEndpointKey,
    timeout: Duration,
) -> Result<Vec<SocketAddr>, QueryError> {
    let lookup = tokio::time::timeout(
        timeout,
        tokio::net::lookup_host((endpoint.host(), endpoint.port())),
    )
    .await
    .map_err(|_| QueryError::Timeout {
        endpoint: endpoint.clone(),
        timeout,
    })?
    .map_err(|source| QueryError::Resolve {
        host: endpoint.host().to_owned(),
        port: endpoint.port(),
        source,
    })?;

    let addrs: Vec<SocketAddr> = lookup.collect();
    if addrs.is_empty() {
        return Err(QueryError::NoAddresses(endpoint.clone()));
    }
    Ok(addrs)
}

async fn probe_single_addr(
    target: SocketAddr,
    proto_pkt: &[u8],
    proto_echo: u64,
    legacy_pkt: &[u8],
    legacy_echo: u64,
    budget: Duration,
) -> Result<Option<ServerPingInfo>, std::io::Error> {
    let bind_addr = matching_unspecified_addr(target);
    let socket = UdpSocket::bind(bind_addr).await?;
    socket.connect(target).await?;

    let started = Instant::now();
    socket.send(proto_pkt).await?;
    socket.send(legacy_pkt).await?;

    let addr_deadline = started + budget;
    let mut buf = [0u8; 2048];
    loop {
        let Some(remaining) = addr_deadline.checked_duration_since(Instant::now()) else {
            return Ok(None);
        };
        match tokio::time::timeout(remaining, socket.recv(&mut buf)).await {
            Ok(Ok(n)) => {
                let rtt_ms = started.elapsed().as_millis().min(u128::from(u32::MAX)) as u32;
                let payload = &buf[..n];
                if let Some(info) = decode_ping_response(payload, proto_echo, rtt_ms)
                    .or_else(|| decode_ping_response(payload, legacy_echo, rtt_ms))
                {
                    return Ok(Some(info));
                }
            }
            Ok(Err(err)) => return Err(err),
            Err(_) => return Ok(None),
        }
    }
}

fn matching_unspecified_addr(target: SocketAddr) -> SocketAddr {
    match target {
        SocketAddr::V4(_) => SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, 0)),
        SocketAddr::V6(_) => SocketAddr::V6(SocketAddrV6::new(Ipv6Addr::UNSPECIFIED, 0, 0, 0)),
    }
}

fn next_echo_pair() -> (u64, u64) {
    let seq = ECHO_COUNTER.fetch_add(2, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos() as u64);
    let proto_echo = nanos ^ seq.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let legacy_echo = proto_echo ^ 0xA5A5_5A5A_F0F0_0F0F;
    (proto_echo, legacy_echo)
}
