//! Local `ws://127.0.0.1:<port>` routed `wss2` signaling server.

mod route;

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::Message;

use self::route::{ServerState, cleanup_client, route_message};
use crate::traits::VdoError;

/// Routing semantics used by [`SignalServer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignalServerMode {
    /// Legacy local test server mode (echoes `joinroom`, emits `error` on missing stream).
    Legacy,
    /// Strict `steveseguin/websocket_server/vdoninja_advanced.js` semantics.
    StrictVdoNinja,
}

/// Lightweight offline routed `wss2` WebSocket signaling server for local and CI E2E tests.
pub struct SignalServer {
    local_addr: SocketAddr,
    shutdown_tx: watch::Sender<bool>,
    accept_task: Option<JoinHandle<()>>,
    state: Arc<Mutex<ServerState>>,
}

impl SignalServer {
    /// Binds a legacy local signaling server on `addr` (use `"127.0.0.1:0"` for ephemeral port).
    pub async fn bind(addr: &str) -> Result<Self, VdoError> {
        Self::bind_with_mode(addr, SignalServerMode::Legacy).await
    }

    /// Binds a strict `vdoninja_advanced.js`-compatible signaling server on `addr`.
    pub async fn bind_strict(addr: &str) -> Result<Self, VdoError> {
        Self::bind_with_mode(addr, SignalServerMode::StrictVdoNinja).await
    }

    /// Binds a local signaling server using the requested [`SignalServerMode`].
    pub async fn bind_with_mode(addr: &str, mode: SignalServerMode) -> Result<Self, VdoError> {
        let listener = TcpListener::bind(addr)
            .await
            .map_err(|err| VdoError::Validation(format!("signal server bind failed: {err}")))?;
        let local_addr = listener.local_addr().map_err(|err| {
            VdoError::Validation(format!("signal server local_addr failed: {err}"))
        })?;
        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
        let state = Arc::new(Mutex::new(ServerState::new(mode)));
        let accept_state = Arc::clone(&state);

        let accept_task = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = shutdown_rx.changed() => {
                        if *shutdown_rx.borrow() {
                            break;
                        }
                    }
                    accepted = listener.accept() => {
                        match accepted {
                            Ok((stream, _)) => {
                                let st = Arc::clone(&accept_state);
                                let rx = shutdown_rx.clone();
                                tokio::spawn(handle_client(stream, st, rx));
                            }
                            Err(_) => break,
                        }
                    }
                }
            }
        });

        Ok(Self {
            local_addr,
            shutdown_tx,
            accept_task: Some(accept_task),
            state,
        })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    pub fn url(&self) -> String {
        format!("ws://{}", self.local_addr)
    }

    /// Returns all raw client JSON messages observed by the server in arrival order.
    pub fn observed_messages(&self) -> Vec<Value> {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .observed_messages
            .clone()
    }

    /// Clears recorded observed messages.
    pub fn clear_observed_messages(&self) {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .observed_messages
            .clear();
    }

    pub async fn shutdown(mut self) {
        let _ = self.shutdown_tx.send(true);
        if let Some(handle) = self.accept_task.take() {
            let _ = handle.await;
        }
    }
}

impl Drop for SignalServer {
    fn drop(&mut self) {
        let _ = self.shutdown_tx.send(true);
    }
}

async fn handle_client(
    stream: TcpStream,
    state: Arc<Mutex<ServerState>>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    let Ok(ws) = accept_async(stream).await else {
        return;
    };
    let (mut ws_tx, mut ws_rx) = ws.split();
    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<String>();

    let uuid = {
        let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
        st.next_id = st.next_id.saturating_add(1);
        let id = format!("peer-{}", st.next_id);
        st.clients.insert(id.clone(), out_tx);
        id
    };

    loop {
        tokio::select! {
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    break;
                }
            }
            out = out_rx.recv() => {
                match out {
                    Some(text) => {
                        if ws_tx.send(Message::Text(text.into())).await.is_err() {
                            break;
                        }
                    }
                    None => break,
                }
            }
            frame = ws_rx.next() => {
                match frame {
                    Some(Ok(Message::Text(text))) => {
                        if let Ok(val) = serde_json::from_str::<Value>(&text) {
                            route_message(&state, &uuid, val);
                        }
                    }
                    Some(Ok(Message::Ping(payload))) => {
                        let _ = ws_tx.send(Message::Pong(payload)).await;
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    Some(Ok(_)) => {}
                }
            }
        }
    }

    cleanup_client(&state, &uuid);
    let _ = ws_tx.send(Message::Close(None)).await;
}
