//! Peer SDP/ICE decryption, unambiguous session resolution, and `PasswordFailed` handling.

mod helpers;

use std::sync::Arc;

use rtc::peer_connection::transport::RTCIceCandidateInit;

use super::VdoCoordinatorEvent;
use super::state::{CoordinatorInner, unsubscribe_with_reason_if_gen};
use crate::protocol::wire::{PeerPayload, PeerRoute, WireSessionDescription};
use crate::webrtc::{PublisherSession, ViewerSession};

pub(crate) use self::helpers::{
    decode_or_fail, mark_publisher_active, mark_publisher_idle_if_empty, parse_wire_candidates,
    wire_to_rtc_sdp,
};

pub(crate) async fn handle_description(
    inner: &Arc<CoordinatorInner>,
    route: PeerRoute,
    payload: PeerPayload,
) {
    let target = resolve_target_session(
        inner,
        route.stream_id.as_deref(),
        &route.peer_uuid,
        payload.kind.as_deref(),
    );
    match target {
        Some(TargetSession::Publisher(pub_sess)) => {
            let Ok(decoded) = decode_or_fail(
                inner,
                &pub_sess.raw_stream_id,
                false,
                &pub_sess.password_mode,
                &payload,
            ) else {
                return;
            };
            if let Ok(wire_sdp) = serde_json::from_value::<WireSessionDescription>(decoded)
                && wire_sdp.sdp_type.eq_ignore_ascii_case("answer")
                && let Ok(rtc_sdp) = wire_to_rtc_sdp(&wire_sdp)
                && matches!(
                    pub_sess
                        .apply_answer(&route.peer_uuid, rtc_sdp, route.session.as_deref())
                        .await,
                    Ok(true)
                )
            {
                mark_publisher_active(
                    inner,
                    &pub_sess.raw_stream_id,
                    pub_sess.generation,
                    &route.peer_uuid,
                );
            }
        }
        Some(TargetSession::Subscriber(sub_sess)) => {
            let Ok(decoded) = decode_or_fail(
                inner,
                &sub_sess.raw_stream_id,
                true,
                &sub_sess.password_mode,
                &payload,
            ) else {
                return;
            };
            if let Ok(wire_sdp) = serde_json::from_value::<WireSessionDescription>(decoded)
                && wire_sdp.sdp_type.eq_ignore_ascii_case("offer")
                && let Ok(rtc_sdp) = wire_to_rtc_sdp(&wire_sdp)
            {
                let _ = sub_sess
                    .accept_offer(route.peer_uuid, rtc_sdp, route.session)
                    .await;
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
    let Some(target) = resolve_target_session(
        inner,
        route.stream_id.as_deref(),
        &route.peer_uuid,
        payload.kind.as_deref(),
    ) else {
        return;
    };
    let (raw_sid, is_sub, mode) = match &target {
        TargetSession::Publisher(p) => (p.raw_stream_id.clone(), false, p.password_mode.clone()),
        TargetSession::Subscriber(s) => (s.raw_stream_id.clone(), true, s.password_mode.clone()),
    };
    let Ok(decoded) = decode_or_fail(inner, &raw_sid, is_sub, &mode, &payload) else {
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
                let _ = p
                    .add_ice_candidate(&route.peer_uuid, init, route.session.as_deref())
                    .await;
            }
            TargetSession::Subscriber(s) => {
                let _ = s
                    .add_ice_candidate(&route.peer_uuid, route.session.as_deref(), init)
                    .await;
            }
        }
    }
}

pub(crate) async fn handle_peer_bye(inner: &Arc<CoordinatorInner>, route: PeerRoute) {
    if let Some(pub_sess) =
        resolve_publisher(inner, route.stream_id.as_deref(), Some(&route.peer_uuid))
        && pub_sess.has_peer_session(&route.peer_uuid, route.session.as_deref())
    {
        pub_sess.remove_peer(&route.peer_uuid).await;
        mark_publisher_idle_if_empty(inner, &pub_sess.raw_stream_id, pub_sess.generation);
        inner.emit(VdoCoordinatorEvent::PeerClosed {
            stream_id: pub_sess.raw_stream_id.clone(),
            reason: "peer bye".to_owned(),
        });
    }
    if let Some(sub_sess) =
        resolve_subscriber(inner, route.stream_id.as_deref(), Some(&route.peer_uuid))
        && sub_sess.matches_peer(&route.peer_uuid, route.session.as_deref())
    {
        let _ = unsubscribe_with_reason_if_gen(
            inner,
            &sub_sess.raw_stream_id,
            "peer bye".into(),
            Some(sub_sess.generation),
        )
        .await;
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
            return Some(Arc::clone(&p.session));
        }
        if let Some(p) = guard.publishers.get(sid) {
            return Some(Arc::clone(&p.session));
        }
        return None;
    }
    peer_uuid.and_then(|uuid| {
        guard
            .publishers
            .values()
            .find(|p| p.session.has_peer(uuid))
            .map(|p| Arc::clone(&p.session))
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
    kind: Option<&str>,
) -> Option<TargetSession> {
    if kind == Some("remote") {
        return resolve_publisher(inner, stream_id, Some(peer_uuid)).map(TargetSession::Publisher);
    }
    if kind == Some("local") {
        return resolve_subscriber(inner, stream_id, Some(peer_uuid))
            .map(TargetSession::Subscriber);
    }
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
            return Some(Arc::clone(&s.session));
        }
        if let Some(s) = guard.subscribers.get(sid) {
            return Some(Arc::clone(&s.session));
        }
        return None;
    }
    peer_uuid.and_then(|uuid| {
        guard
            .subscribers
            .values()
            .find(|s| s.session.matches_peer(uuid, None))
            .map(|s| Arc::clone(&s.session))
    })
}
