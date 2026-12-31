//! Strict `steveseguin/websocket_server/vdoninja_advanced.js` routing handlers.

use serde_json::{Map, Value, json};

use super::{Deliveries, ServerState, forward_direct, link_peers, read_id};

pub(super) fn route_strict(
    st: &mut ServerState,
    sender: &str,
    req: Option<&str>,
    obj: &mut Map<String, Value>,
    deliveries: &mut Deliveries,
) {
    match req {
        Some("joinroom") => handle_joinroom(st, sender, obj, deliveries),
        Some("seed") => handle_seed(st, sender, obj, deliveries),
        Some("play") => handle_play(st, sender, obj, deliveries),
        None => forward_direct(st, sender, obj, true, deliveries),
        Some(_) => {}
    }
}

fn handle_joinroom(
    st: &mut ServerState,
    sender: &str,
    obj: &Map<String, Value>,
    deliveries: &mut Deliveries,
) {
    let Some(room) = read_id(obj, "roomid").map(|r| r.to_ascii_lowercase()) else {
        return;
    };
    if st.client_room.contains_key(sender) {
        return;
    }
    st.client_room.insert(sender.to_owned(), room.clone());
    let members = st.rooms.entry(room).or_default();
    let existing: Vec<String> = members.iter().cloned().collect();
    let list: Vec<Value> = existing
        .iter()
        .map(|member| {
            let mut entry = Map::new();
            entry.insert("UUID".into(), Value::String(member.clone()));
            if let Some(sid) = st.owner_stream.get(member) {
                entry.insert("streamID".into(), Value::String(sid.clone()));
            }
            Value::Object(entry)
        })
        .collect();
    members.insert(sender.to_owned());
    if let Some(tx) = st.clients.get(sender) {
        deliveries.push((
            tx.clone(),
            json!({"request": "listing", "list": list}).to_string(),
        ));
    }
    let mut notice = Map::new();
    notice.insert("request".into(), "someonejoined".into());
    notice.insert("UUID".into(), Value::String(sender.to_owned()));
    if let Some(sid) = st.owner_stream.get(sender) {
        notice.insert("streamID".into(), Value::String(sid.clone()));
    }
    let notice_str = Value::Object(notice).to_string();
    for other in existing {
        if let Some(tx) = st.clients.get(&other) {
            deliveries.push((tx.clone(), notice_str.clone()));
        }
    }
}

fn handle_seed(
    st: &mut ServerState,
    sender: &str,
    obj: &Map<String, Value>,
    deliveries: &mut Deliveries,
) {
    let Some(sid) = read_id(obj, "streamID") else {
        return;
    };
    if let Some(existing_sid) = st.owner_stream.get(sender)
        && existing_sid != &sid
    {
        push_alert(
            st,
            sender,
            "Stream ID cannot change on an existing connection.",
            deliveries,
        );
        return;
    }
    if let Some((owner, _)) = st.streams.get(&sid)
        && owner != sender
        && st.clients.contains_key(owner)
    {
        push_alert(st, sender, "Stream ID is already in use.", deliveries);
        return;
    }
    let is_reseed = st.owner_stream.get(sender).is_some_and(|s| s == &sid);
    let room = st.client_room.get(sender).cloned();
    st.streams
        .insert(sid.clone(), (sender.to_owned(), room.clone()));
    st.owner_stream.insert(sender.to_owned(), sid.clone());
    if is_reseed {
        return;
    }
    if let Some(room_id) = room {
        if let Some(members) = st.rooms.get(&room_id) {
            let msg =
                json!({"request": "videoaddedtoroom", "UUID": sender, "streamID": sid}).to_string();
            for member in members {
                if member != sender
                    && let Some(tx) = st.clients.get(member)
                {
                    deliveries.push((tx.clone(), msg.clone()));
                }
            }
        }
    } else if let Some(watchers) = st.callback_view.remove(&sid)
        && let Some(tx) = st.clients.get(sender).cloned()
    {
        for viewer in watchers {
            link_peers(&mut st.peer_links, &viewer, sender);
            deliveries.push((
                tx.clone(),
                json!({"request": "offerSDP", "UUID": viewer}).to_string(),
            ));
        }
    }
}

fn handle_play(
    st: &mut ServerState,
    sender: &str,
    obj: &Map<String, Value>,
    deliveries: &mut Deliveries,
) {
    let Some(sid) = read_id(obj, "streamID") else {
        return;
    };
    let Some((seeder, seeder_room)) = st.streams.get(&sid).cloned() else {
        queue_callback(st, &sid, sender);
        return;
    };
    if seeder == sender {
        return;
    }
    if seeder_room.is_some() && st.client_room.get(sender) != seeder_room.as_ref() {
        queue_callback(st, &sid, sender);
        return;
    }
    link_peers(&mut st.peer_links, sender, &seeder);
    if let Some(tx) = st.clients.get(&seeder) {
        deliveries.push((
            tx.clone(),
            json!({"request": "offerSDP", "UUID": sender}).to_string(),
        ));
    }
}

fn queue_callback(st: &mut ServerState, sid: &str, viewer: &str) {
    let queue = st.callback_view.entry(sid.to_owned()).or_default();
    if !queue.iter().any(|v| v == viewer) {
        queue.push(viewer.to_owned());
    }
}

fn push_alert(st: &ServerState, target: &str, message: &str, deliveries: &mut Deliveries) {
    if let Some(tx) = st.clients.get(target) {
        deliveries.push((
            tx.clone(),
            json!({"request": "alert", "message": message}).to_string(),
        ));
    }
}
