//! Peer SDP/ICE decryption, session resolution, and `PasswordFailed` handling.

use std::sync::Arc;

use rtc::peer_connection::sdp::RTCSessionDescription;
use rtc::peer_connection::transport::RTCIceCandidateInit;
use serde_json::Value;

use super::VdoCoordinatorEvent;
use super::state::{CoordinatorInner, unsubscribe_with_reason};
use crate::protocol::crypto::decode_peer_payload;
use crate::protocol::sanitize::{DEFAULT_SALT, PasswordMode};
use crate::protocol::wire::{PeerPayload, PeerRoute, WireIceCandidate, WireSessionDescription};
use crate::traits::{VdoError, VdoStreamState};
use crate::webrtc::{PublisherSession, ViewerSession};

pub(crate) async fn handle_description(
    inner: &Arc<CoordinatorInner>,
    route: PeerRoute,
    payload: PeerPayload,
) {
    let target = resolve_target_session(inner, route.stream_id.as_deref(), &route.peer_uuid);
    match target {
        Some(TargetSession::Publisher(pub_sess)) => {
            let Ok(decoded) = decode_or_fail(
                inner,
                &pub_sess.raw_stream_id,
                &pub_sess.password_mode,
                &payload,
            ) else {
                return;
            };
            if let Ok(wire_sdp) = serde_json::from_value::<WireSessionDescription>(decoded)
                && let Ok(rtc_sdp) = wire_to_rtc_sdp(&wire_sdp)
                && pub_sess
                    .apply_answer(&route.peer_uuid, rtc_sdp)
                    .await
                    .is_ok()
            {
                mark_publisher_active(inner, &pub_sess.raw_stream_id, &route.peer_uuid);
            }
        }
        Some(TargetSession::Subscriber(sub_sess)) => {
            let Ok(decoded) = decode_or_fail(
                inner,
                &sub_sess.raw_stream_id,
                &sub_sess.password_mode,
                &payload,
            ) else {
                return;
            };
            if let Ok(wire_sdp) = serde_json::from_value::<WireSessionDescription>(decoded)
                && let Ok(rtc_sdp) = wire_to_rtc_sdp(&wire_sdp)
            {
                let _ = sub_sess.accept_offer(route.peer_uuid, rtc_sdp).await;
            }
        }
        None => {}
    }
}

pub(crate) async fn handle_candidates(
    inner: &Arc<CoordinatorInner>,
    route: PeerRoute,
    payload: PeerPayload,
) {
    let Some(target) = resolve_target_session(inner, route.stream_id.as_deref(), &route.peer_uuid)
    else {
        return;
    };
    let (raw_sid, mode) = match &target {
        TargetSession::Publisher(p) => (p.raw_stream_id.clone(), p.password_mode.clone()),
        TargetSession::Subscriber(s) => (s.raw_stream_id.clone(), s.password_mode.clone()),
    };
    let Ok(decoded) = decode_or_fail(inner, &raw_sid, &mode, &payload) else {
        return;
    };
    for wire in parse_wire_candidates(decoded) {
        let init = RTCIceCandidateInit {
            candidate: wire.candidate,
            sdp_mid: wire.sdp_mid,
            sdp_mline_index: wire.sdp_m_line_index,
            username_fragment: wire.username_fragment,
            url: None,
        };
        match &target {
            TargetSession::Publisher(p) => {
                let _ = p.add_ice_candidate(&route.peer_uuid, init).await;
            }
            TargetSession::Subscriber(s) => {
                let _ = s.add_ice_candidate(&route.peer_uuid, init).await;
            }
        }
    }
}

pub(crate) async fn handle_peer_bye(inner: &Arc<CoordinatorInner>, route: PeerRoute) {
    if let Some(pub_sess) =
        resolve_publisher(inner, route.stream_id.as_deref(), Some(&route.peer_uuid))
        && pub_sess.has_peer(&route.peer_uuid)
    {
        pub_sess.remove_peer(&route.peer_uuid).await;
        inner.emit(VdoCoordinatorEvent::PeerClosed {
            stream_id: pub_sess.raw_stream_id.clone(),
            reason: "peer bye".to_owned(),
        });
        return;
    }
    if let Some(sub_sess) =
        resolve_subscriber(inner, route.stream_id.as_deref(), Some(&route.peer_uuid))
    {
        let _ = unsubscribe_with_reason(inner, &sub_sess.raw_stream_id, "peer bye".into()).await;
    }
}

pub(crate) fn resolve_publisher(
    inner: &Arc<CoordinatorInner>,
    stream_id: Option<&str>,
    peer_uuid: Option<&str>,
) -> Option<Arc<PublisherSession>> {
    let guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(sid) = stream_id {
        if let Some(raw) = guard.hashed_to_raw_pub.get(sid)
            && let Some(p) = guard.publishers.get(raw)
        {
            return Some(Arc::clone(p));
        }
        if let Some(p) = guard.publishers.get(sid) {
            return Some(Arc::clone(p));
        }
    }
    peer_uuid.and_then(|uuid| {
        guard
            .publishers
            .values()
            .find(|p| p.has_peer(uuid))
            .cloned()
    })
}

enum TargetSession {
    Publisher(Arc<PublisherSession>),
    Subscriber(Arc<ViewerSession>),
}

fn resolve_target_session(
    inner: &Arc<CoordinatorInner>,
    stream_id: Option<&str>,
    peer_uuid: &str,
) -> Option<TargetSession> {
    if let Some(p) = resolve_publisher(inner, stream_id, Some(peer_uuid)) {
        return Some(TargetSession::Publisher(p));
    }
    resolve_subscriber(inner, stream_id, Some(peer_uuid)).map(TargetSession::Subscriber)
}

fn resolve_subscriber(
    inner: &Arc<CoordinatorInner>,
    stream_id: Option<&str>,
    peer_uuid: Option<&str>,
) -> Option<Arc<ViewerSession>> {
    let guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(sid) = stream_id {
        if let Some(raw) = guard.hashed_to_raw_sub.get(sid)
            && let Some(s) = guard.subscribers.get(raw)
        {
            return Some(Arc::clone(s));
        }
        if let Some(s) = guard.subscribers.get(sid) {
            return Some(Arc::clone(s));
        }
    }
    peer_uuid.and_then(|uuid| {
        guard
            .subscribers
            .values()
            .find(|s| s.matches_peer(uuid))
            .cloned()
    })
}

fn decode_or_fail(
    inner: &Arc<CoordinatorInner>,
    raw_sid: &str,
    mode: &PasswordMode,
    payload: &PeerPayload,
) -> Result<Value, ()> {
    decode_peer_payload(&payload.data, payload.vector.as_deref(), mode, DEFAULT_SALT).map_err(
        |_| {
            emit_password_failed(inner, raw_sid);
        },
    )
}

fn mark_publisher_active(inner: &Arc<CoordinatorInner>, stream_id: &str, peer_uuid: &str) {
    let updated = {
        let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.stream_infos.get_mut(stream_id).map(|info| {
            info.peer_id = Some(peer_uuid.to_owned());
            info.state = VdoStreamState::Active;
            info.clone()
        })
    };
    if let Some(info) = updated {
        inner.emit(VdoCoordinatorEvent::StreamUpdated(info));
    }
}

fn emit_password_failed(inner: &Arc<CoordinatorInner>, stream_id: &str) {
    let updated = {
        let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.stream_infos.get_mut(stream_id).map(|info| {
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

fn wire_to_rtc_sdp(wire: &WireSessionDescription) -> Result<RTCSessionDescription, VdoError> {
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

fn parse_wire_candidates(val: Value) -> Vec<WireIceCandidate> {
    if let Ok(list) = serde_json::from_value::<Vec<WireIceCandidate>>(val.clone()) {
        return list;
    }
    if let Ok(one) = serde_json::from_value::<WireIceCandidate>(val) {
        return vec![one];
    }
    Vec::new()
}
