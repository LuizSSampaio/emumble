//! Lightweight offline routed `wss2` WebSocket signaling server for local and CI E2E tests.

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::Message;

use crate::traits::VdoError;

/// Local `ws://127.0.0.1:<port>` routed `wss2` signaling server.
pub struct SignalServer {
    local_addr: SocketAddr,
    shutdown_tx: watch::Sender<bool>,
    accept_task: Option<JoinHandle<()>>,
}

#[derive(Default)]
struct ServerState {
    next_id: u64,
    clients: HashMap<String, mpsc::UnboundedSender<String>>,
    rooms: HashMap<String, HashSet<String>>,
    client_room: HashMap<String, String>,
    streams: HashMap<String, (String, Option<String>)>,
    peer_links: HashMap<String, HashSet<String>>,
}

impl SignalServer {
    /// Binds a local signaling server on `addr` (use `"127.0.0.1:0"` for an ephemeral port).
    pub async fn bind(addr: &str) -> Result<Self, VdoError> {
        let listener = TcpListener::bind(addr)
            .await
            .map_err(|err| VdoError::Validation(format!("signal server bind failed: {err}")))?;
        let local_addr = listener.local_addr().map_err(|err| {
            VdoError::Validation(format!("signal server local_addr failed: {err}"))
        })?;
        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
        let state = Arc::new(Mutex::new(ServerState::default()));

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
                                let st = Arc::clone(&state);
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
        })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    pub fn url(&self) -> String {
        format!("ws://{}", self.local_addr)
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
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    Some(Ok(_)) => {}
                }
            }
        }
    }

    cleanup_client(&state, &uuid);
    let _ = ws_tx.send(Message::Close(None)).await;
}

fn route_message(state: &Arc<Mutex<ServerState>>, sender: &str, mut val: Value) {
    let Some(obj) = val.as_object_mut() else {
        return;
    };
    let req = obj
        .get("request")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let mut deliveries: Vec<(mpsc::UnboundedSender<String>, String)> = Vec::new();

    {
        let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
        match req.as_deref() {
            Some("joinroom") => {
                if let Some(room) = obj.get("roomid").and_then(Value::as_str).map(str::to_owned) {
                    if let Some(prev) = st.client_room.insert(sender.to_owned(), room.clone())
                        && let Some(members) = st.rooms.get_mut(&prev)
                    {
                        members.remove(sender);
                    }
                    let members = st.rooms.entry(room.clone()).or_default();
                    let others: Vec<String> =
                        members.iter().filter(|m| *m != sender).cloned().collect();
                    members.insert(sender.to_owned());

                    if let Some(tx) = st.clients.get(sender) {
                        deliveries.push((
                            tx.clone(),
                            json!({"request": "joinroom", "roomid": room, "UUID": sender})
                                .to_string(),
                        ));
                        let listing: Vec<String> = st
                            .streams
                            .iter()
                            .filter(|(_, (_, r))| r.as_deref() == Some(&room))
                            .map(|(sid, _)| sid.clone())
                            .collect();
                        if !listing.is_empty() {
                            deliveries.push((tx.clone(), json!({"listing": listing}).to_string()));
                        }
                    }
                    let joined_msg = json!({"someonejoined": sender, "UUID": sender}).to_string();
                    for other in others {
                        if let Some(tx) = st.clients.get(&other) {
                            deliveries.push((tx.clone(), joined_msg.clone()));
                        }
                    }
                }
            }
            Some("seed") => {
                if let Some(sid) = obj
                    .get("streamID")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                {
                    let room = st.client_room.get(sender).cloned();
                    st.streams
                        .insert(sid.clone(), (sender.to_owned(), room.clone()));
                    if let Some(room_id) = room
                        && let Some(members) = st.rooms.get(&room_id)
                    {
                        let msg = json!({"videoaddedtoroom": sid, "streamID": sid, "UUID": sender})
                            .to_string();
                        for member in members {
                            if member != sender
                                && let Some(tx) = st.clients.get(member)
                            {
                                deliveries.push((tx.clone(), msg.clone()));
                            }
                        }
                    }
                }
            }
            Some("play") => {
                if let Some(sid) = obj
                    .get("streamID")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                {
                    if let Some((pub_uuid, _)) = st.streams.get(&sid).cloned() {
                        link_peers(&mut st.peer_links, sender, &pub_uuid);
                        if let Some(tx) = st.clients.get(&pub_uuid) {
                            deliveries.push((
                                tx.clone(),
                                json!({"request": "offerSDP", "UUID": sender, "streamID": sid})
                                    .to_string(),
                            ));
                        }
                    } else if let Some(tx) = st.clients.get(sender) {
                        deliveries.push((
                            tx.clone(),
                            json!({"error": "stream not found", "streamID": sid}).to_string(),
                        ));
                    }
                }
            }
            _ => {
                if let Some(target) = obj.get("UUID").and_then(Value::as_str).map(str::to_owned) {
                    obj.insert("UUID".to_owned(), Value::String(sender.to_owned()));
                    link_peers(&mut st.peer_links, sender, &target);
                    if let Some(tx) = st.clients.get(&target) {
                        deliveries.push((tx.clone(), Value::Object(obj.clone()).to_string()));
                    }
                }
            }
        }
    }

    for (tx, msg) in deliveries {
        let _ = tx.send(msg);
    }
}

fn link_peers(links: &mut HashMap<String, HashSet<String>>, a: &str, b: &str) {
    links.entry(a.to_owned()).or_default().insert(b.to_owned());
    links.entry(b.to_owned()).or_default().insert(a.to_owned());
}

fn cleanup_client(state: &Arc<Mutex<ServerState>>, uuid: &str) {
    let mut deliveries: Vec<mpsc::UnboundedSender<String>> = Vec::new();
    {
        let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
        st.clients.remove(uuid);
        if let Some(room) = st.client_room.remove(uuid)
            && let Some(members) = st.rooms.get_mut(&room)
        {
            members.remove(uuid);
        }
        st.streams.retain(|_, (owner, _)| owner != uuid);
        if let Some(peers) = st.peer_links.remove(uuid) {
            for peer in peers {
                if let Some(peer_set) = st.peer_links.get_mut(&peer) {
                    peer_set.remove(uuid);
                }
                if let Some(tx) = st.clients.get(&peer) {
                    deliveries.push(tx.clone());
                }
            }
        }
    }
    let bye_msg = json!({"UUID": uuid, "bye": true}).to_string();
    for tx in deliveries {
        let _ = tx.send(bye_msg.clone());
    }
}
