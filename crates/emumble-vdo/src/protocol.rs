//! VDO.ninja protocol primitives: sanitization, hashing/encryption, TURN discovery, and wire messages.

use std::sync::Arc;

use serde_json::{Map, Value};

use crate::traits::VdoError;

pub mod crypto;
pub mod sanitize;
pub mod turn;
pub mod wire;

#[cfg(test)]
mod turn_tests;
#[cfg(test)]
mod vectors_tests;

pub use crypto::{
    browser_aes_bytes, decode_peer_payload, decrypt_message, encode_peer_payload, encrypt_message,
    encrypt_with_iv, generate_hash, hash_room, hash_room_for_mode, hash_stream_id,
    hash_stream_id_for_mode, key_for, key_phrase, stream_hash_suffix,
};
pub use sanitize::{
    DEFAULT_PASSWORD, DEFAULT_SALT, MAX_SANITIZED_LABEL_LEN, MAX_SANITIZED_ROOM_LEN,
    MAX_SANITIZED_STREAM_ID_LEN, PasswordMode, ROOM_HASH_LENGTH, STREAM_HASH_LENGTH,
    effective_salt, encode_uri_component, sanitize_label, sanitize_password, sanitize_room,
    sanitize_stream_id,
};
pub use turn::{
    DEFAULT_STUN_SERVERS, DEFAULT_TURN_SERVERS_URL, TurnServerCandidate, fallback_turn_servers,
    fetch_turn_servers, select_turn_servers, should_discover_turn,
};
pub use wire::{
    InboundSignalMessage, OutboundSignalMessage, PeerPayload, PeerRoute, WireIceCandidate,
    WireSessionDescription,
};

/// Builds a `rustls::ClientConfig` trusting `webpki_roots::TLS_SERVER_ROOTS` via `aws-lc-rs`.
pub fn build_rustls_client_config() -> Result<rustls::ClientConfig, VdoError> {
    let mut root_store = rustls::RootCertStore::empty();
    root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|err| VdoError::Validation(format!("TLS protocol init failed: {err}")))
        .map(|builder| {
            builder
                .with_root_certificates(root_store)
                .with_no_client_auth()
        })
}

/// Parses a raw JSON text frame from VDO.ninja signaling into [`InboundSignalMessage`].
pub fn parse_inbound_signal(raw_json: &str) -> Result<InboundSignalMessage, VdoError> {
    let val: Value = serde_json::from_str(raw_json)
        .map_err(|err| VdoError::Validation(format!("invalid signaling JSON: {err}")))?;
    Ok(classify_inbound_value(val))
}

/// Classifies a parsed JSON `Value` into [`InboundSignalMessage`].
pub fn classify_inbound_value(val: Value) -> InboundSignalMessage {
    let Some(obj) = val.as_object() else {
        return InboundSignalMessage::Unknown(val);
    };
    let req = str_field(obj, "request");
    if let Some(message) = extract_notice(obj, req.as_deref(), "error", "signaling error") {
        return InboundSignalMessage::Error { message };
    }
    if let Some(message) = extract_notice(obj, req.as_deref(), "alert", "signaling alert") {
        return InboundSignalMessage::Alert { message };
    }
    let peer_uuid = str_field(obj, "UUID");
    let stream_id = str_field(obj, "streamID").or_else(|| str_field(obj, "streamid"));
    if let Some(uuid) = peer_uuid.clone()
        && let Some(msg) = classify_peer_msg(obj, req.as_deref(), uuid, stream_id.clone())
    {
        return msg;
    }
    if req.as_deref() == Some("play") || obj.contains_key("play") {
        return InboundSignalMessage::Play {
            peer_uuid,
            stream_id,
        };
    }
    if req.as_deref() == Some("joinroom") || obj.contains_key("joinroom") {
        return InboundSignalMessage::JoinRoom {
            room_id: str_field(obj, "roomid"),
            peer_uuid,
            stream_id,
        };
    }
    if let Some(v) = obj.get("videoaddedtoroom") {
        let sid = v
            .as_str()
            .map(str::to_owned)
            .or_else(|| {
                v.as_object()
                    .and_then(|m| str_field(m, "streamID").or_else(|| str_field(m, "streamid")))
            })
            .or(stream_id)
            .unwrap_or_default();
        return InboundSignalMessage::VideoAddedToRoom {
            stream_id: sid,
            peer_uuid,
        };
    }
    if req.as_deref() == Some("videoaddedtoroom") {
        return InboundSignalMessage::VideoAddedToRoom {
            stream_id: stream_id.unwrap_or_default(),
            peer_uuid,
        };
    }
    if obj.contains_key("someonejoined") || req.as_deref() == Some("someonejoined") {
        let joined = obj
            .get("someonejoined")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or(peer_uuid);
        return InboundSignalMessage::SomeoneJoined {
            peer_uuid: joined,
            stream_id,
            raw: val,
        };
    }
    if let Some(listing) = obj.get("listing") {
        return InboundSignalMessage::Listing {
            streams: extract_listing_streams(listing),
            raw: val,
        };
    }
    if matches!(req.as_deref(), Some("listing" | "transferred")) {
        let streams = obj
            .get("list")
            .or_else(|| obj.get("streams"))
            .map(extract_listing_streams)
            .unwrap_or_default();
        return InboundSignalMessage::Listing { streams, raw: val };
    }
    InboundSignalMessage::Unknown(val)
}

fn extract_notice(
    obj: &Map<String, Value>,
    req: Option<&str>,
    key: &str,
    fallback: &str,
) -> Option<String> {
    str_field(obj, key).or_else(|| {
        (req == Some(key)).then(|| str_field(obj, "message").unwrap_or_else(|| fallback.into()))
    })
}

fn classify_peer_msg(
    obj: &Map<String, Value>,
    req: Option<&str>,
    peer_uuid: String,
    stream_id: Option<String>,
) -> Option<InboundSignalMessage> {
    let route = PeerRoute {
        peer_uuid,
        stream_id,
        session: str_field(obj, "session"),
    };
    let make_payload = |data: &Value| PeerPayload {
        data: data.clone(),
        vector: str_field(obj, "vector"),
        kind: str_field(obj, "type"),
    };
    if let Some(desc) = obj.get("description") {
        return Some(InboundSignalMessage::Description {
            route,
            payload: make_payload(desc),
        });
    }
    if let Some(cands) = obj.get("candidates") {
        return Some(InboundSignalMessage::Candidates {
            route,
            payload: make_payload(cands),
        });
    }
    if let Some(cand) = obj.get("candidate") {
        return Some(InboundSignalMessage::Candidate {
            route,
            payload: make_payload(cand),
        });
    }
    if obj.contains_key("bye") {
        return Some(InboundSignalMessage::Bye { route });
    }
    if obj.contains_key("hangup") {
        return Some(InboundSignalMessage::Hangup { route });
    }
    if obj.contains_key("iceRestartRequest") {
        return Some(InboundSignalMessage::IceRestartRequest { route });
    }
    (req == Some("offerSDP") || obj.contains_key("offerSDP"))
        .then_some(InboundSignalMessage::OfferSdp { route })
}

fn str_field(obj: &Map<String, Value>, key: &str) -> Option<String> {
    obj.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn extract_listing_streams(val: &Value) -> Vec<String> {
    val.as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    item.as_str().map(str::to_owned).or_else(|| {
                        item.as_object().and_then(|m| {
                            str_field(m, "streamID").or_else(|| str_field(m, "streamid"))
                        })
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}
