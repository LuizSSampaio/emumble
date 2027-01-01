//! Decoding, SDP/ICE parsing, and publisher status helpers for signaling dispatch.

use std::sync::Arc;

use rtc::peer_connection::sdp::RTCSessionDescription;
use serde_json::Value;

use crate::live::VdoCoordinatorEvent;
use crate::live::state::CoordinatorInner;
use crate::protocol::crypto::decode_peer_payload;
use crate::protocol::sanitize::{DEFAULT_SALT, PasswordMode};
use crate::protocol::wire::{PeerPayload, WireIceCandidate, WireSessionDescription};
use crate::traits::{VdoError, VdoStreamState};

pub(crate) fn decode_or_fail(
    inner: &Arc<CoordinatorInner>,
    raw_sid: &str,
    is_sub: bool,
    mode: &PasswordMode,
    payload: &PeerPayload,
) -> Result<Value, ()> {
    decode_peer_payload(&payload.data, payload.vector.as_deref(), mode, DEFAULT_SALT).map_err(
        |_| {
            emit_password_failed(inner, raw_sid, is_sub);
        },
    )
}

pub(crate) fn mark_publisher_active(
    inner: &Arc<CoordinatorInner>,
    stream_id: &str,
    generation: u64,
    peer_uuid: &str,
) {
    let updated = {
        let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let is_live = guard
            .publishers
            .get(stream_id)
            .is_some_and(|e| e.session.generation == generation && e.session.has_peer(peer_uuid));
        if !is_live {
            return;
        }
        guard.pub_stream_infos.get_mut(stream_id).map(|info| {
            info.peer_id = Some(peer_uuid.to_owned());
            info.state = VdoStreamState::Active;
            info.clone()
        })
    };
    if let Some(info) = updated {
        inner.emit(VdoCoordinatorEvent::StreamUpdated(info));
    }
}

pub(crate) fn mark_publisher_idle_if_empty(
    inner: &Arc<CoordinatorInner>,
    stream_id: &str,
    generation: u64,
) {
    let updated = {
        let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let is_empty = guard
            .publishers
            .get(stream_id)
            .is_some_and(|e| e.session.generation == generation && e.session.peer_count() == 0);
        if !is_empty {
            return;
        }
        guard.pub_stream_infos.get_mut(stream_id).map(|info| {
            info.peer_id = None;
            if info.state == VdoStreamState::Active {
                info.state = VdoStreamState::Announced;
            }
            info.clone()
        })
    };
    if let Some(info) = updated {
        inner.emit(VdoCoordinatorEvent::StreamUpdated(info));
    }
}

fn emit_password_failed(inner: &Arc<CoordinatorInner>, stream_id: &str, is_sub: bool) {
    let updated = {
        let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let map = if is_sub {
            &mut guard.sub_stream_infos
        } else {
            &mut guard.pub_stream_infos
        };
        map.get_mut(stream_id).map(|info| {
            info.state = VdoStreamState::Failed;
            info.clone()
        })
    };
    if let Some(info) = updated {
        inner.emit(VdoCoordinatorEvent::StreamUpdated(info));
    }
    inner.emit(VdoCoordinatorEvent::PasswordFailed {
        stream_id: stream_id.to_owned(),
    });
}

pub(crate) fn wire_to_rtc_sdp(
    wire: &WireSessionDescription,
) -> Result<RTCSessionDescription, VdoError> {
    match wire.sdp_type.to_ascii_lowercase().as_str() {
        "offer" => RTCSessionDescription::offer(wire.sdp.clone())
            .map_err(|e| VdoError::Validation(format!("invalid SDP offer: {e}"))),
        "answer" => RTCSessionDescription::answer(wire.sdp.clone())
            .map_err(|e| VdoError::Validation(format!("invalid SDP answer: {e}"))),
        "pranswer" => RTCSessionDescription::pranswer(wire.sdp.clone())
            .map_err(|e| VdoError::Validation(format!("invalid SDP pranswer: {e}"))),
        other => Err(VdoError::Validation(format!("unknown SDP type '{other}'"))),
    }
}

pub(crate) fn parse_wire_candidates(val: Value) -> Vec<WireIceCandidate> {
    if let Ok(list) = serde_json::from_value::<Vec<WireIceCandidate>>(val.clone()) {
        return list;
    }
    if let Ok(one) = serde_json::from_value::<WireIceCandidate>(val) {
        return vec![one];
    }
    Vec::new()
}
