//! Async VDO.ninja WebSocket signaling client and reconnect/intent state tracking.

use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use tokio_tungstenite::{WebSocketStream, client_async};
use url::Url;

use crate::protocol::build_rustls_client_config;
use crate::traits::VdoError;

pub mod client;
pub mod state;

pub use client::{SignalingClient, SignalingEvent};
pub use state::{IntentRegistry, ReconnectPolicy};

/// Plain TCP or `tokio-rustls` TLS stream used by [`tokio_tungstenite::client_async`].
pub(crate) enum SignalingStream {
    Plain(TcpStream),
    Tls(Box<TlsStream<TcpStream>>),
}

impl AsyncRead for SignalingStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Plain(s) => Pin::new(s).poll_read(cx, buf),
            Self::Tls(s) => Pin::new(&mut **s).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for SignalingStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Self::Plain(s) => Pin::new(s).poll_write(cx, buf),
            Self::Tls(s) => Pin::new(&mut **s).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Plain(s) => Pin::new(s).poll_flush(cx),
            Self::Tls(s) => Pin::new(&mut **s).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Plain(s) => Pin::new(s).poll_shutdown(cx),
            Self::Tls(s) => Pin::new(&mut **s).poll_shutdown(cx),
        }
    }
}

pub(crate) async fn connect_websocket(
    url_str: &str,
    timeout: Duration,
) -> Result<WebSocketStream<SignalingStream>, VdoError> {
    let parsed = Url::parse(url_str)
        .map_err(|err| VdoError::Validation(format!("invalid signaling URL: {err}")))?;
    let host = parsed
        .host_str()
        .ok_or_else(|| VdoError::Validation("signaling URL missing host".to_owned()))?
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_owned();
    let is_tls = match parsed.scheme() {
        "wss" => true,
        "ws" => false,
        other => {
            return Err(VdoError::Validation(format!(
                "unsupported signaling URL scheme '{other}'"
            )));
        }
    };
    let port = parsed
        .port_or_known_default()
        .unwrap_or(if is_tls { 443 } else { 80 });

    let fut = async {
        let tcp = TcpStream::connect((host.as_str(), port))
            .await
            .map_err(|err| VdoError::Validation(format!("signaling TCP connect failed: {err}")))?;
        let transport = if is_tls {
            let connector = TlsConnector::from(Arc::new(build_rustls_client_config()?));
            let server_name = rustls::pki_types::ServerName::try_from(host)
                .map_err(|_| VdoError::Validation("invalid signaling TLS hostname".to_owned()))?;
            let tls = connector
                .connect(server_name, tcp)
                .await
                .map_err(|err| VdoError::Validation(format!("signaling TLS failed: {err}")))?;
            SignalingStream::Tls(Box::new(tls))
        } else {
            SignalingStream::Plain(tcp)
        };
        let (ws, _) = client_async(url_str, transport)
            .await
            .map_err(|err| VdoError::Validation(format!("WebSocket handshake failed: {err}")))?;
        Ok::<_, VdoError>(ws)
    };

    tokio::time::timeout(timeout, fut)
        .await
        .map_err(|_| VdoError::Validation("signaling WebSocket connection timed out".to_owned()))?
}

pub(crate) async fn send_bye_and_close(
    ws: &mut WebSocketStream<SignalingStream>,
    inner: &Arc<std::sync::Mutex<IntentRegistry>>,
) {
    use crate::protocol::{OutboundSignalMessage, PeerRoute};
    use futures_util::SinkExt;
    use tokio_tungstenite::tungstenite::Message;

    let peers = inner
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take_known_peers();
    for peer_uuid in peers {
        let bye = OutboundSignalMessage::Bye {
            route: PeerRoute {
                peer_uuid,
                stream_id: None,
                session: None,
            },
        };
        if let Ok(json) = bye.to_json_string() {
            let _ = ws.send(Message::Text(json.into())).await;
        }
    }
    let _ = ws.send(Message::Close(None)).await;
    let _ = ws.close(None).await;
}

pub(crate) enum ClientCmd {
    Send(crate::protocol::OutboundSignalMessage),
    Shutdown(tokio::sync::oneshot::Sender<()>),
}

pub(crate) enum SessionOutcome {
    Shutdown,
    Dropped(String),
}

pub(crate) async fn pump_session(
    ws: &mut WebSocketStream<SignalingStream>,
    cmd_rx: &mut tokio::sync::mpsc::UnboundedReceiver<ClientCmd>,
    inner: &Arc<std::sync::Mutex<IntentRegistry>>,
    events_tx: &tokio::sync::broadcast::Sender<SignalingEvent>,
    attempt: &mut u32,
) -> SessionOutcome {
    use crate::protocol::parse_inbound_signal;
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;

    loop {
        tokio::select! {
            cmd = cmd_rx.recv() => match cmd {
                Some(ClientCmd::Send(msg)) => {
                    if let Ok(json) = msg.to_json_string()
                        && ws.send(Message::Text(json.into())).await.is_err()
                    {
                        return SessionOutcome::Dropped("signaling send failed".to_owned());
                    }
                }
                Some(ClientCmd::Shutdown(ack)) => {
                    send_bye_and_close(ws, inner).await;
                    let _ = ack.send(());
                    let _ = events_tx.send(SignalingEvent::Disconnected {
                        reason: "client disconnected".to_owned(),
                    });
                    return SessionOutcome::Shutdown;
                }
                None => {
                    send_bye_and_close(ws, inner).await;
                    return SessionOutcome::Shutdown;
                }
            },
            frame = ws.next() => match frame {
                Some(Ok(Message::Text(text))) => {
                    *attempt = 0;
                    if let Ok(parsed) = parse_inbound_signal(&text) {
                        let _ = events_tx.send(SignalingEvent::Message(parsed));
                    }
                }
                Some(Ok(Message::Ping(payload))) => {
                    let _ = ws.send(Message::Pong(payload)).await;
                }
                Some(Ok(Message::Close(_))) | None => {
                    return SessionOutcome::Dropped("signaling WebSocket closed".to_owned());
                }
                Some(Ok(_)) => {}
                Some(Err(err)) => {
                    return SessionOutcome::Dropped(format!("signaling WebSocket error: {err}"));
                }
            }
        }
    }
}

pub(crate) fn set_state(
    inner: &Arc<std::sync::Mutex<IntentRegistry>>,
    events_tx: &tokio::sync::broadcast::Sender<SignalingEvent>,
    state: crate::traits::VdoSignalingState,
) {
    inner.lock().unwrap_or_else(|e| e.into_inner()).state = state;
    let _ = events_tx.send(SignalingEvent::StateChanged(state));
}
