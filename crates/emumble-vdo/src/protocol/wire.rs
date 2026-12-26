use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub use super::crypto::{decode_peer_payload, encode_peer_payload};
pub use super::{classify_inbound_value, parse_inbound_signal};
use crate::traits::VdoError;

/// SDP description object exchanged inside a VDO.ninja signaling `description` message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireSessionDescription {
    #[serde(rename = "type")]
    pub sdp_type: String,
    pub sdp: String,
}

/// ICE candidate object exchanged inside VDO.ninja `candidate` / `candidates` messages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WireIceCandidate {
    pub candidate: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sdp_mid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sdp_m_line_index: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub username_fragment: Option<String>,
}

/// Common routing metadata attached to UUID-routed peer signaling messages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerRoute {
    pub peer_uuid: String,
    pub stream_id: Option<String>,
    pub session: Option<String>,
}

/// Encrypted or plaintext peer payload paired with optional AES IV `vector` and `type`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerPayload {
    pub data: Value,
    pub vector: Option<String>,
    pub kind: Option<String>,
}

/// Outbound routed `wss2` signaling request or UUID-routed peer message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutboundSignalMessage {
    JoinRoom {
        room_id: String,
        claim: bool,
        stream_id: Option<String>,
    },
    Seed {
        stream_id: String,
    },
    Play {
        stream_id: String,
    },
    Description {
        route: PeerRoute,
        payload: PeerPayload,
    },
    Candidates {
        route: PeerRoute,
        payload: PeerPayload,
    },
    Candidate {
        route: PeerRoute,
        payload: PeerPayload,
    },
    Bye {
        route: PeerRoute,
    },
    IceRestartRequest {
        route: PeerRoute,
    },
}

impl OutboundSignalMessage {
    /// Serializes this message into the VDO.ninja `wss2` JSON wire representation.
    pub fn to_json_value(&self) -> Value {
        let mut obj = Map::new();
        match self {
            Self::JoinRoom {
                room_id,
                claim,
                stream_id,
            } => {
                obj.insert("request".into(), "joinroom".into());
                obj.insert("roomid".into(), room_id.clone().into());
                obj.insert("claim".into(), (*claim).into());
                set_opt(&mut obj, "streamID", stream_id.as_deref());
            }
            Self::Seed { stream_id } => {
                obj.insert("request".into(), "seed".into());
                obj.insert("streamID".into(), stream_id.clone().into());
            }
            Self::Play { stream_id } => {
                obj.insert("request".into(), "play".into());
                obj.insert("streamID".into(), stream_id.clone().into());
            }
            Self::Description { route, payload } => {
                insert_peer(&mut obj, route, "description", payload);
            }
            Self::Candidates { route, payload } => {
                insert_peer(&mut obj, route, "candidates", payload);
            }
            Self::Candidate { route, payload } => {
                insert_peer(&mut obj, route, "candidate", payload);
            }
            Self::Bye { route } => insert_flag(&mut obj, route, "bye"),
            Self::IceRestartRequest { route } => insert_flag(&mut obj, route, "iceRestartRequest"),
        }
        Value::Object(obj)
    }

    /// Serializes this message to a JSON string.
    pub fn to_json_string(&self) -> Result<String, VdoError> {
        serde_json::to_string(&self.to_json_value())
            .map_err(|err| VdoError::Validation(format!("failed to serialize wire message: {err}")))
    }
}

/// Parsed inbound routed `wss2` signaling event or peer payload.
#[derive(Debug, Clone, PartialEq)]
pub enum InboundSignalMessage {
    OfferSdp {
        route: PeerRoute,
    },
    Play {
        peer_uuid: Option<String>,
        stream_id: Option<String>,
    },
    JoinRoom {
        room_id: Option<String>,
        peer_uuid: Option<String>,
        stream_id: Option<String>,
    },
    Description {
        route: PeerRoute,
        payload: PeerPayload,
    },
    Candidate {
        route: PeerRoute,
        payload: PeerPayload,
    },
    Candidates {
        route: PeerRoute,
        payload: PeerPayload,
    },
    Bye {
        route: PeerRoute,
    },
    Hangup {
        route: PeerRoute,
    },
    IceRestartRequest {
        route: PeerRoute,
    },
    Listing {
        streams: Vec<String>,
        raw: Value,
    },
    VideoAddedToRoom {
        stream_id: String,
        peer_uuid: Option<String>,
    },
    SomeoneJoined {
        peer_uuid: Option<String>,
        stream_id: Option<String>,
        raw: Value,
    },
    Alert {
        message: String,
    },
    Error {
        message: String,
    },
    Unknown(Value),
}

fn insert_peer(obj: &mut Map<String, Value>, route: &PeerRoute, key: &str, payload: &PeerPayload) {
    obj.insert("UUID".into(), route.peer_uuid.clone().into());
    set_opt(obj, "streamID", route.stream_id.as_deref());
    set_opt(obj, "session", route.session.as_deref());
    obj.insert(key.into(), payload.data.clone());
    set_opt(obj, "vector", payload.vector.as_deref());
    set_opt(obj, "type", payload.kind.as_deref());
}

fn insert_flag(obj: &mut Map<String, Value>, route: &PeerRoute, key: &str) {
    obj.insert("UUID".into(), route.peer_uuid.clone().into());
    set_opt(obj, "streamID", route.stream_id.as_deref());
    set_opt(obj, "session", route.session.as_deref());
    obj.insert(key.into(), Value::Bool(true));
}

fn set_opt(obj: &mut Map<String, Value>, key: &str, val: Option<&str>) {
    if let Some(v) = val {
        obj.insert(key.to_owned(), Value::String(v.to_owned()));
    }
}
