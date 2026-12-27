use std::fmt;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use url::Url;

use super::build_rustls_client_config;
use crate::traits::{VdoError, VdoIceServer};

/// Default public TURN discovery endpoint used when no custom ICE servers are configured.
pub const DEFAULT_TURN_SERVERS_URL: &str = "https://turnservers.vdo.ninja/";
/// Default public STUN servers matching `steveseguin/ninjasdk`.
pub const DEFAULT_STUN_SERVERS: [&str; 2] = [
    "stun:stun.l.google.com:19302",
    "stun:stun.cloudflare.com:3478",
];
const TURN_FETCH_TIMEOUT: Duration = Duration::from_secs(4);
const MAX_TURN_RESPONSE_BYTES: usize = 256 * 1024;

/// Candidate TURN/STUN server entry returned by TURN discovery or built-in fallbacks.
#[derive(Clone, PartialEq, Eq)]
pub struct TurnServerCandidate {
    pub urls: Vec<String>,
    pub username: Option<String>,
    pub credential: Option<String>,
    pub tz_offset_minutes: i32,
}

impl fmt::Debug for TurnServerCandidate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TurnServerCandidate")
            .field("urls", &self.urls)
            .field("username", &self.username)
            .field(
                "credential",
                &self.credential.as_ref().map(|_| "[REDACTED]"),
            )
            .field("tz_offset_minutes", &self.tz_offset_minutes)
            .finish()
    }
}

impl TurnServerCandidate {
    /// Converts this candidate into a validated [`VdoIceServer`].
    pub fn into_ice_server(self) -> VdoIceServer {
        VdoIceServer {
            urls: self.urls,
            username: self.username,
            credential: self.credential,
        }
    }
}

/// Built-in fallback ICE/STUN servers used when TURN discovery is disabled or unreachable.
pub fn fallback_turn_servers() -> Vec<VdoIceServer> {
    vec![VdoIceServer {
        urls: DEFAULT_STUN_SERVERS
            .iter()
            .map(|s| (*s).to_owned())
            .collect(),
        username: None,
        credential: None,
    }]
}

/// Selects the closest 2 UDP TURN relays (unless `force_tcp`) and 1 TCP/TLS TURN relay
/// by UTC timezone offset distance, falling back to [`fallback_turn_servers`] if empty.
pub fn select_turn_servers(
    candidates: &[TurnServerCandidate],
    tz_offset_minutes: i32,
    force_tcp: bool,
) -> Vec<VdoIceServer> {
    let mut udp = Vec::new();
    let mut tcp = Vec::new();
    for (idx, cand) in candidates.iter().enumerate() {
        if cand.urls.is_empty() {
            continue;
        }
        let diff = (i64::from(cand.tz_offset_minutes) - i64::from(tz_offset_minutes)).abs() % 1440;
        let dist = diff.min(1440 - diff);
        let is_tcp = cand.urls.iter().any(|u| {
            let l = u.to_ascii_lowercase();
            l.starts_with("turns:") || l.contains("transport=tcp")
        });
        if is_tcp {
            tcp.push((dist, idx));
        } else {
            udp.push((dist, idx));
        }
    }
    udp.sort_unstable();
    tcp.sort_unstable();

    let mut selected = Vec::new();
    if !force_tcp {
        selected.extend(
            udp.iter()
                .take(2)
                .map(|&(_, i)| candidates[i].clone().into_ice_server()),
        );
    }
    let tcp_limit = if force_tcp { 3 } else { 1 };
    selected.extend(
        tcp.iter()
            .take(tcp_limit)
            .map(|&(_, i)| candidates[i].clone().into_ice_server()),
    );
    if selected.is_empty() {
        fallback_turn_servers()
    } else {
        selected
    }
}

/// Returns `true` only when `ice_servers` is empty, `turn_discovery_enabled` is `true`,
/// and `signaling_url` does not target a loopback host (`127.0.0.1`, `localhost`, `[::1]`).
pub fn should_discover_turn(
    ice_servers: &[VdoIceServer],
    turn_discovery_enabled: bool,
    signaling_url: &str,
) -> bool {
    if !ice_servers.is_empty() || !turn_discovery_enabled {
        return false;
    }
    let Ok(parsed) = Url::parse(signaling_url) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let stripped = host.trim_start_matches('[').trim_end_matches(']');
    if stripped.eq_ignore_ascii_case("localhost") {
        return false;
    }
    stripped
        .parse::<IpAddr>()
        .map_or(true, |ip| !ip.is_loopback())
}

/// Fetches TURN servers over HTTPS (`tokio-rustls` + `webpki-roots`) with a 4-second timeout,
/// gracefully falling back to [`fallback_turn_servers`] on any error.
pub async fn fetch_turn_servers(
    url_str: &str,
    tz_offset_minutes: i32,
    force_tcp: bool,
) -> Vec<VdoIceServer> {
    match tokio::time::timeout(
        TURN_FETCH_TIMEOUT,
        fetch_turn_inner(url_str, tz_offset_minutes, force_tcp),
    )
    .await
    {
        Ok(Ok(servers)) if !servers.is_empty() => servers,
        Ok(Ok(_)) => fallback_turn_servers(),
        Ok(Err(err)) => {
            tracing::debug!(error = %err, "TURN discovery failed; using fallback STUN servers");
            fallback_turn_servers()
        }
        Err(_) => {
            tracing::debug!("TURN discovery timed out; using fallback STUN servers");
            fallback_turn_servers()
        }
    }
}

async fn fetch_turn_inner(
    url_str: &str,
    tz_offset_minutes: i32,
    force_tcp: bool,
) -> Result<Vec<VdoIceServer>, VdoError> {
    let parsed =
        Url::parse(url_str).map_err(|e| VdoError::Validation(format!("invalid TURN URL: {e}")))?;
    if parsed.scheme() != "https" {
        return Err(VdoError::Validation(
            "TURN discovery URL must use https://".into(),
        ));
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| VdoError::Validation("TURN URL missing host".into()))?
        .to_owned();
    let port = parsed.port_or_known_default().unwrap_or(443);
    let path = parsed.query().map_or_else(
        || parsed.path().to_owned(),
        |q| format!("{}?{q}", parsed.path()),
    );

    let connector = TlsConnector::from(Arc::new(build_rustls_client_config()?));
    let sni = rustls::pki_types::ServerName::try_from(host.clone())
        .map_err(|_| VdoError::Validation("invalid TURN server TLS hostname".into()))?;
    let tcp = TcpStream::connect((host.as_str(), port))
        .await
        .map_err(|e| VdoError::Validation(format!("TURN TCP connect failed: {e}")))?;
    let mut tls = connector
        .connect(sni, tcp)
        .await
        .map_err(|e| VdoError::Validation(format!("TURN TLS handshake failed: {e}")))?;

    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nAccept: application/json\r\nConnection: close\r\n\r\n"
    );
    tls.write_all(req.as_bytes())
        .await
        .map_err(|e| VdoError::Validation(format!("TURN HTTP write failed: {e}")))?;

    let mut raw = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let n = tls
            .read(&mut chunk)
            .await
            .map_err(|e| VdoError::Validation(format!("TURN HTTP read failed: {e}")))?;
        if n == 0 {
            break;
        }
        if raw.len().saturating_add(n) > MAX_TURN_RESPONSE_BYTES {
            return Err(VdoError::Validation(
                "TURN response exceeded size limit".into(),
            ));
        }
        raw.extend_from_slice(&chunk[..n]);
    }
    let candidates = parse_http_json_response(&raw)?;
    Ok(select_turn_servers(
        &candidates,
        tz_offset_minutes,
        force_tcp,
    ))
}

fn parse_http_json_response(raw: &[u8]) -> Result<Vec<TurnServerCandidate>, VdoError> {
    let sep = b"\r\n\r\n";
    let pos = raw
        .windows(sep.len())
        .position(|w| w == sep)
        .ok_or_else(|| VdoError::Validation("malformed TURN HTTP response".into()))?;
    let header = std::str::from_utf8(&raw[..pos])
        .map_err(|_| VdoError::Validation("non-UTF-8 TURN HTTP headers".into()))?;
    let status = header.lines().next().unwrap_or_default();
    if !status.contains(" 200 ") {
        return Err(VdoError::Validation(format!(
            "TURN endpoint status: {status}"
        )));
    }
    let val: Value = serde_json::from_slice(&raw[pos + sep.len()..])
        .map_err(|e| VdoError::Validation(format!("invalid TURN JSON: {e}")))?;
    let list = match &val {
        Value::Array(items) => items.as_slice(),
        Value::Object(map) => map
            .get("iceServers")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]),
        _ => &[],
    };
    Ok(list
        .iter()
        .filter_map(|entry| {
            let obj = entry.as_object()?;
            let urls = match obj.get("urls")? {
                Value::String(u) => vec![u.clone()],
                Value::Array(arr) => arr
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect(),
                _ => return None,
            };
            Some(TurnServerCandidate {
                urls,
                username: obj
                    .get("username")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                credential: obj
                    .get("credential")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                tz_offset_minutes: obj.get("tz").and_then(Value::as_i64).unwrap_or(0) as i32,
            })
        })
        .collect())
}
