use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use url::Url;

use super::UpdateError;

const MAX_REDIRECTS: usize = 5;
const MAX_HEADER_BYTES: usize = 64 * 1024;
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);
const DOWNLOAD_TIMEOUT_THRESHOLD_BYTES: usize = 4 * 1024 * 1024;

type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send + 'static>>;

/// Minimal HTTP response returned by [`UpdateHttp`] clients.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        let lower = name.to_ascii_lowercase();
        self.headers
            .iter()
            .find(|(key, _)| key == &lower)
            .map(|(_, value)| value.as_str())
    }

    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// Injectable HTTPS transport so update checks can be tested without network access.
pub trait UpdateHttp: Send + Sync {
    fn get(&self, url: String, max_bytes: usize) -> BoxFuture<Result<HttpResponse, UpdateError>>;
}

/// Production HTTPS client using `tokio-rustls` with `aws-lc-rs` and `webpki-roots`.
#[derive(Clone, Debug, Default)]
pub struct HttpsHttpClient;

impl UpdateHttp for HttpsHttpClient {
    fn get(&self, url: String, max_bytes: usize) -> BoxFuture<Result<HttpResponse, UpdateError>> {
        Box::pin(async move { fetch_https(&url, max_bytes).await })
    }
}

async fn fetch_https(url: &str, max_bytes: usize) -> Result<HttpResponse, UpdateError> {
    let timeout = if max_bytes > DOWNLOAD_TIMEOUT_THRESHOLD_BYTES {
        DOWNLOAD_TIMEOUT
    } else {
        CHECK_TIMEOUT
    };
    let mut current = url.to_owned();
    for _ in 0..=MAX_REDIRECTS {
        let response = tokio::time::timeout(timeout, fetch_single(&current, max_bytes))
            .await
            .map_err(|_| UpdateError::Http("request timed out".to_owned()))??;
        if matches!(response.status, 301 | 302 | 303 | 307 | 308) {
            let location = response.header("location").ok_or_else(|| {
                UpdateError::InvalidResponse("redirect response missing Location".to_owned())
            })?;
            current = resolve_redirect(&current, location)?;
            continue;
        }
        return Ok(response);
    }
    Err(UpdateError::InvalidResponse(
        "too many HTTP redirects".to_owned(),
    ))
}

async fn fetch_single(url: &str, max_bytes: usize) -> Result<HttpResponse, UpdateError> {
    let parsed = Url::parse(url).map_err(|e| UpdateError::Http(format!("invalid URL: {e}")))?;
    if parsed.scheme() != "https" {
        return Err(UpdateError::Http(
            "only https:// URLs are supported".to_owned(),
        ));
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| UpdateError::Http("URL is missing a host".to_owned()))?
        .to_owned();
    let port = parsed.port_or_known_default().unwrap_or(443);
    let host_header = if port == 443 {
        host.clone()
    } else {
        format!("{host}:{port}")
    };
    let mut path = parsed.path().to_owned();
    if path.is_empty() {
        path.push('/');
    }
    if let Some(query) = parsed.query() {
        path.push('?');
        path.push_str(query);
    }

    let tcp = TcpStream::connect((host.as_str(), port))
        .await
        .map_err(|e| UpdateError::Http(format!("TCP connect failed: {e}")))?;
    let connector = TlsConnector::from(Arc::new(build_tls_config()?));
    let server_name = rustls::pki_types::ServerName::try_from(host)
        .map_err(|_| UpdateError::Http("invalid TLS hostname".to_owned()))?;
    let mut tls = connector
        .connect(server_name, tcp)
        .await
        .map_err(|e| UpdateError::Http(format!("TLS handshake failed: {e}")))?;
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: {host_header}\r\nUser-Agent: emumble/{}\r\nAccept: */*\r\nConnection: close\r\n\r\n",
        emumble_core::APP_VERSION
    );
    tls.write_all(request.as_bytes())
        .await
        .map_err(|e| UpdateError::Http(format!("HTTP write failed: {e}")))?;
    tls.flush()
        .await
        .map_err(|e| UpdateError::Http(format!("HTTP flush failed: {e}")))?;

    let limit = max_bytes.saturating_add(MAX_HEADER_BYTES);
    let mut raw = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        let n = tls
            .read(&mut chunk)
            .await
            .map_err(|e| UpdateError::Http(format!("HTTP read failed: {e}")))?;
        if n == 0 {
            break;
        }
        if raw.len().saturating_add(n) > limit {
            return Err(UpdateError::Http(
                "HTTP response exceeded size limit".to_owned(),
            ));
        }
        raw.extend_from_slice(&chunk[..n]);
    }
    let response = parse_http_response(&raw)?;
    if response.body.len() > max_bytes {
        return Err(UpdateError::Http(
            "HTTP body exceeded size limit".to_owned(),
        ));
    }
    Ok(response)
}

fn build_tls_config() -> Result<rustls::ClientConfig, UpdateError> {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let builder = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| UpdateError::Http(format!("TLS protocol init failed: {e}")))?;
    Ok(builder.with_root_certificates(roots).with_no_client_auth())
}

pub(super) fn resolve_redirect(base: &str, location: &str) -> Result<String, UpdateError> {
    let base_url =
        Url::parse(base).map_err(|e| UpdateError::Http(format!("invalid base URL: {e}")))?;
    let next = base_url
        .join(location)
        .map_err(|e| UpdateError::Http(format!("invalid redirect URL: {e}")))?;
    if next.scheme() != "https" || next.host_str().is_none() {
        return Err(UpdateError::Http(
            "redirects must stay on https://".to_owned(),
        ));
    }
    Ok(next.to_string())
}

/// Parses raw HTTP/1.x bytes into status, headers, and decoded body.
pub fn parse_http_response(raw: &[u8]) -> Result<HttpResponse, UpdateError> {
    let (header_bytes, body) = split_head(raw)?;
    let head = std::str::from_utf8(header_bytes)
        .map_err(|_| UpdateError::InvalidResponse("headers are not UTF-8".to_owned()))?;
    let mut lines = head.split(['\r', '\n']).filter(|line| !line.is_empty());
    let status_line = lines
        .next()
        .ok_or_else(|| UpdateError::InvalidResponse("missing status line".to_owned()))?;
    let mut status_parts = status_line.split_whitespace();
    let version = status_parts
        .next()
        .ok_or_else(|| UpdateError::InvalidResponse("missing HTTP version".to_owned()))?;
    if !version.starts_with("HTTP/") {
        return Err(UpdateError::InvalidResponse(
            "invalid status line".to_owned(),
        ));
    }
    let status = status_parts
        .next()
        .ok_or_else(|| UpdateError::InvalidResponse("missing status code".to_owned()))?
        .parse::<u16>()
        .map_err(|_| UpdateError::InvalidResponse("invalid status code".to_owned()))?;
    let mut headers = Vec::new();
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            return Err(UpdateError::InvalidResponse(
                "malformed HTTP header".to_owned(),
            ));
        };
        headers.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
    }
    let chunked = headers.iter().any(|(name, value)| {
        name == "transfer-encoding" && value.to_ascii_lowercase().contains("chunked")
    });
    let mut decoded = if chunked {
        decode_chunked(body)?
    } else {
        body.to_vec()
    };
    if let Some((_, value)) = headers.iter().find(|(name, _)| name == "content-length") {
        let expected = value
            .parse::<usize>()
            .map_err(|_| UpdateError::InvalidResponse("invalid Content-Length".to_owned()))?;
        if decoded.len() < expected {
            return Err(UpdateError::InvalidResponse(
                "HTTP body shorter than Content-Length".to_owned(),
            ));
        }
        decoded.truncate(expected);
    }
    Ok(HttpResponse {
        status,
        headers,
        body: decoded,
    })
}

fn split_head(raw: &[u8]) -> Result<(&[u8], &[u8]), UpdateError> {
    if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
        return Ok((&raw[..pos], &raw[pos + 4..]));
    }
    if let Some(pos) = raw.windows(2).position(|w| w == b"\n\n") {
        return Ok((&raw[..pos], &raw[pos + 2..]));
    }
    Err(UpdateError::InvalidResponse(
        "HTTP response missing header terminator".to_owned(),
    ))
}

fn decode_chunked(mut body: &[u8]) -> Result<Vec<u8>, UpdateError> {
    let mut out = Vec::new();
    loop {
        let line_end = find_line_end(body)
            .ok_or_else(|| UpdateError::InvalidResponse("truncated chunk header".to_owned()))?;
        let line = &body[..line_end.0];
        body = &body[line_end.1..];
        let size_text = std::str::from_utf8(line)
            .map_err(|_| UpdateError::InvalidResponse("invalid chunk size".to_owned()))?
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        if size_text.is_empty() {
            return Err(UpdateError::InvalidResponse("empty chunk size".to_owned()));
        }
        let size = usize::from_str_radix(size_text, 16)
            .map_err(|_| UpdateError::InvalidResponse("invalid chunk size".to_owned()))?;
        if size == 0 {
            return Ok(out);
        }
        if body.len() < size {
            return Err(UpdateError::InvalidResponse(
                "truncated chunk body".to_owned(),
            ));
        }
        out.extend_from_slice(&body[..size]);
        body = &body[size..];
        if body.starts_with(b"\r\n") {
            body = &body[2..];
        } else if body.starts_with(b"\n") {
            body = &body[1..];
        } else if !body.is_empty() {
            return Err(UpdateError::InvalidResponse(
                "missing chunk terminator".to_owned(),
            ));
        }
    }
}

fn find_line_end(raw: &[u8]) -> Option<(usize, usize)> {
    if let Some(pos) = raw.windows(2).position(|w| w == b"\r\n") {
        return Some((pos, pos + 2));
    }
    raw.iter()
        .position(|b| *b == b'\n')
        .map(|pos| (pos, pos + 1))
}
