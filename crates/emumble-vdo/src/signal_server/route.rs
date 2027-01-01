//! Message routing state and legacy handlers for [`SignalServer`].

mod strict;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use serde_json::{Map, Value, json};
use tokio::sync::mpsc;

use super::SignalServerMode;

pub(super) type Deliveries = Vec<(mpsc::UnboundedSender<String>, String)>;

pub(super) struct ServerState {
    pub mode: SignalServerMode,
    pub next_id: u64,
    pub clients: HashMap<String, mpsc::UnboundedSender<String>>,
    pub rooms: HashMap<String, HashSet<String>>,
    pub client_room: HashMap<String, String>,
    /// Legacy: `streamID -> (owner_uuid, optional_room)`.
    pub streams: HashMap<String, (String, Option<String>)>,
    /// Strict: `owner_uuid -> streamID` (immutable per connection).
    pub owner_stream: HashMap<String, String>,
    /// Strict: `streamID -> queued viewer UUIDs waiting for seed/room match`.
    pub callback_view: HashMap<String, Vec<String>>,
    pub peer_links: HashMap<String, HashSet<String>>,
    pub observed_messages: Vec<Value>,
}

impl ServerState {
    pub(super) fn new(mode: SignalServerMode) -> Self {
        Self {
            mode,
            next_id: 0,
            clients: HashMap::new(),
            rooms: HashMap::new(),
            client_room: HashMap::new(),
            streams: HashMap::new(),
            owner_stream: HashMap::new(),
            callback_view: HashMap::new(),
            peer_links: HashMap::new(),
            observed_messages: Vec::new(),
        }
    }
}

pub(super) fn route_message(state: &Arc<Mutex<ServerState>>, sender: &str, mut val: Value) {
    let mut deliveries: Deliveries = Vec::new();
    {
        let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
        st.observed_messages.push(val.clone());
        let Some(obj) = val.as_object_mut() else {
            return;
        };
        let req = obj
            .get("request")
            .and_then(Value::as_str)
            .map(str::to_owned);
        match st.mode {
            SignalServerMode::Legacy => {
                route_legacy(&mut st, sender, req.as_deref(), obj, &mut deliveries);
            }
            SignalServerMode::StrictVdoNinja => {
                strict::route_strict(&mut st, sender, req.as_deref(), obj, &mut deliveries);
            }
        }
    }
    for (tx, msg) in deliveries {
        let _ = tx.send(msg);
    }
}

fn route_legacy(
    st: &mut ServerState,
    sender: &str,
    req: Option<&str>,
    obj: &mut Map<String, Value>,
    deliveries: &mut Deliveries,
) {
    match req {
        Some("joinroom") => {
            if let Some(room) = read_id(obj, "roomid") {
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
                        json!({"request": "joinroom", "roomid": room, "UUID": sender}).to_string(),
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
            if let Some(sid) = read_id(obj, "streamID") {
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
            if let Some(sid) = read_id(obj, "streamID") {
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
        _ => forward_direct(st, sender, obj, false, deliveries),
    }
}

pub(super) fn forward_direct(
    st: &mut ServerState,
    sender: &str,
    obj: &mut Map<String, Value>,
    strip_from: bool,
    deliveries: &mut Deliveries,
) {
    let Some(target) = obj.get("UUID").and_then(Value::as_str).map(str::to_owned) else {
        return;
    };
    obj.insert("UUID".to_owned(), Value::String(sender.to_owned()));
    if strip_from {
        obj.remove("from");
    }
    link_peers(&mut st.peer_links, sender, &target);
    if let Some(tx) = st.clients.get(&target) {
        deliveries.push((tx.clone(), Value::Object(obj.clone()).to_string()));
    }
}

pub(super) fn read_id(obj: &Map<String, Value>, key: &str) -> Option<String> {
    obj.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

pub(super) fn link_peers(links: &mut HashMap<String, HashSet<String>>, a: &str, b: &str) {
    links.entry(a.to_owned()).or_default().insert(b.to_owned());
    links.entry(b.to_owned()).or_default().insert(a.to_owned());
}

pub(super) fn cleanup_client(state: &Arc<Mutex<ServerState>>, uuid: &str) {
    let mut deliveries: Vec<mpsc::UnboundedSender<String>> = Vec::new();
    {
        let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
        st.clients.remove(uuid);
        if let Some(room) = st.client_room.remove(uuid)
            && let Some(members) = st.rooms.get_mut(&room)
        {
            members.remove(uuid);
            if members.is_empty() {
                st.rooms.remove(&room);
            }
        }
        st.owner_stream.remove(uuid);
        st.streams.retain(|_, (owner, _)| owner != uuid);
        for queue in st.callback_view.values_mut() {
            queue.retain(|v| v != uuid);
        }
        st.callback_view.retain(|_, q| !q.is_empty());
        if let Some(peers) = st.peer_links.remove(uuid) {
            for peer in peers {
                if let Some(peer_set) = st.peer_links.get_mut(&peer) {
                    peer_set.remove(uuid);
                }
                if st.mode == SignalServerMode::Legacy
                    && let Some(tx) = st.clients.get(&peer)
                {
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
