//! Dedicated publisher WebSocket event loop.

use std::sync::Arc;

use rtc::peer_connection::transport::RTCIceCandidateInit;
use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use tracing::warn;

use crate::live::VdoCoordinatorEvent;
use crate::live::signal_dispatch::{
    decode_or_fail, mark_publisher_active, mark_publisher_idle_if_empty, parse_wire_candidates,
    wire_to_rtc_sdp,
};
use crate::live::state::CoordinatorInner;
use crate::protocol::wire::{InboundSignalMessage, WireSessionDescription};
use crate::signaling::SignalingEvent;
use crate::traits::VdoSignalingState;
use crate::webrtc::PublisherSession;

pub(crate) fn spawn_publisher_signal_loop(
    inner: Arc<CoordinatorInner>,
    session: Arc<PublisherSession>,
    early_events: Vec<SignalingEvent>,
    mut rx: broadcast::Receiver<SignalingEvent>,
    generation: u64,
) -> JoinHandle<()> {
    let raw_sid = session.raw_stream_id.clone();
    tokio::spawn(async move {
        for evt in early_events {
            if !inner.is_pub_current(&raw_sid, generation) {
                return;
            }
            handle_publisher_event(&inner, &session, evt, generation).await;
        }
        loop {
            match rx.recv().await {
                Ok(evt) => {
                    if !inner.is_pub_current(&raw_sid, generation) {
                        break;
                    }
                    handle_publisher_event(&inner, &session, evt, generation).await;
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    })
}

async fn handle_publisher_event(
    inner: &Arc<CoordinatorInner>,
    session: &Arc<PublisherSession>,
    evt: SignalingEvent,
    generation: u64,
) {
    let raw_sid = &session.raw_stream_id;
    match evt {
        SignalingEvent::StateChanged(st) => {
            update_pub_sig_state(inner, raw_sid, generation, st);
        }
        SignalingEvent::Disconnected { .. } => {
            update_pub_sig_state(inner, raw_sid, generation, VdoSignalingState::Disconnected);
        }
        SignalingEvent::Message(msg) => {
            match msg {
                InboundSignalMessage::OfferSdp { route } => {
                    if route.stream_id.as_deref().is_some_and(|s| {
                        s != session.hashed_stream_id && s != session.raw_stream_id
                    }) {
                        return;
                    }
                    let _ = session.add_viewer(route.peer_uuid).await;
                }
                InboundSignalMessage::Play {
                    peer_uuid: Some(peer_uuid),
                    ..
                } => {
                    let _ = session.add_viewer(peer_uuid).await;
                }
                InboundSignalMessage::Description { route, payload } => {
                    let Ok(decoded) =
                        decode_or_fail(inner, raw_sid, false, &session.password_mode, &payload)
                    else {
                        return;
                    };
                    if let Ok(wire_sdp) = serde_json::from_value::<WireSessionDescription>(decoded)
                        && wire_sdp.sdp_type.eq_ignore_ascii_case("answer")
                        && let Ok(rtc_sdp) = wire_to_rtc_sdp(&wire_sdp)
                        && matches!(
                            session
                                .apply_answer(&route.peer_uuid, rtc_sdp, route.session.as_deref())
                                .await,
                            Ok(true)
                        )
                    {
                        mark_publisher_active(inner, raw_sid, generation, &route.peer_uuid);
                    }
                }
                InboundSignalMessage::Candidate { route, payload }
                | InboundSignalMessage::Candidates { route, payload } => {
                    if payload.kind.as_deref() == Some("local") {
                        return;
                    }
                    let Ok(decoded) =
                        decode_or_fail(inner, raw_sid, false, &session.password_mode, &payload)
                    else {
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
                        let _ = session
                            .add_ice_candidate(&route.peer_uuid, init, route.session.as_deref())
                            .await;
                    }
                }
                InboundSignalMessage::Bye { route } | InboundSignalMessage::Hangup { route } => {
                    if session.has_peer_session(&route.peer_uuid, route.session.as_deref()) {
                        session.remove_peer(&route.peer_uuid).await;
                        mark_publisher_idle_if_empty(inner, raw_sid, generation);
                        inner.emit(VdoCoordinatorEvent::PeerClosed {
                            stream_id: raw_sid.clone(),
                            reason: "peer bye".to_owned(),
                        });
                    }
                }
                InboundSignalMessage::IceRestartRequest { route } => {
                    let _ = session.restart_ice(&route.peer_uuid).await;
                }
                InboundSignalMessage::Alert { message } => {
                    warn!(stream_id = %raw_sid, alert = %message, "VDO.ninja publisher signaling alert");
                }
                _ => {}
            }
        }
    }
}

fn update_pub_sig_state(
    inner: &Arc<CoordinatorInner>,
    raw_sid: &str,
    generation: u64,
    state: VdoSignalingState,
) {
    {
        let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = guard.publishers.get_mut(raw_sid)
            && entry.session.generation == generation
        {
            entry.signaling_state = state;
        }
    }
    inner.recompute_signaling_state();
}
