//! Dedicated subscriber WebSocket event loop with bounded `play` retry.

use std::sync::Arc;
use std::time::{Duration, Instant};

use rtc::peer_connection::transport::RTCIceCandidateInit;
use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use tracing::warn;

use crate::live::signal_dispatch::{decode_or_fail, parse_wire_candidates, wire_to_rtc_sdp};
use crate::live::state::{CoordinatorInner, unsubscribe_with_reason_if_gen};
use crate::protocol::wire::{InboundSignalMessage, OutboundSignalMessage, WireSessionDescription};
use crate::signaling::{SignalingClient, SignalingEvent};
use crate::traits::VdoSignalingState;
use crate::webrtc::ViewerSession;

const RETRY_DELAYS: [Duration; 3] = [
    Duration::from_millis(1_500),
    Duration::from_millis(3_000),
    Duration::from_millis(6_000),
];
const RETRY_DEBOUNCE: Duration = Duration::from_millis(100);
const LISTING_RETRY_COOLDOWN: Duration = Duration::from_millis(500);

pub(crate) fn spawn_subscriber_signal_loop(
    inner: Arc<CoordinatorInner>,
    session: Arc<ViewerSession>,
    signaling: SignalingClient,
    early_events: Vec<SignalingEvent>,
    mut rx: broadcast::Receiver<SignalingEvent>,
    generation: u64,
) -> JoinHandle<()> {
    let raw_sid = session.raw_stream_id.clone();
    tokio::spawn(async move {
        let mut last_retry_at: Option<Instant> = None;
        let mut last_play_sent_at = Instant::now();
        for evt in early_events {
            if !inner.is_sub_current(&raw_sid, generation) {
                return;
            }
            if handle_subscriber_event(
                &inner,
                &session,
                &signaling,
                evt,
                generation,
                false,
                &mut last_retry_at,
                &mut last_play_sent_at,
            )
            .await
            {
                return;
            }
        }
        let mut retry_idx = 0usize;
        let retry_sleep = tokio::time::sleep(RETRY_DELAYS[0]);
        tokio::pin!(retry_sleep);
        loop {
            tokio::select! {
                _ = &mut retry_sleep, if retry_idx < RETRY_DELAYS.len() => {
                    if !inner.is_sub_current(&raw_sid, generation) {
                        break;
                    }
                    if !session.has_received_offer()
                        && signaling.state() == VdoSignalingState::Connected
                    {
                        let _ = signaling.send(OutboundSignalMessage::Play {
                            stream_id: session.hashed_stream_id.clone(),
                        });
                        last_play_sent_at = Instant::now();
                    }
                    retry_idx += 1;
                    if retry_idx < RETRY_DELAYS.len() {
                        retry_sleep.as_mut().reset(tokio::time::Instant::now() + RETRY_DELAYS[retry_idx]);
                    }
                }
                res = rx.recv() => match res {
                    Ok(evt) => {
                        if !inner.is_sub_current(&raw_sid, generation) {
                            break;
                        }
                        if handle_subscriber_event(
                            &inner,
                            &session,
                            &signaling,
                            evt,
                            generation,
                            true,
                            &mut last_retry_at,
                            &mut last_play_sent_at,
                        )
                        .await
                        {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        }
    })
}

/// Returns `true` when the subscriber loop should terminate after spawning teardown.
#[allow(clippy::too_many_arguments)]
async fn handle_subscriber_event(
    inner: &Arc<CoordinatorInner>,
    session: &Arc<ViewerSession>,
    signaling: &SignalingClient,
    evt: SignalingEvent,
    generation: u64,
    allow_retry: bool,
    last_retry_at: &mut Option<Instant>,
    last_play_sent_at: &mut Instant,
) -> bool {
    let raw_sid = &session.raw_stream_id;
    match evt {
        SignalingEvent::StateChanged(st) => {
            if st == VdoSignalingState::Connected {
                *last_play_sent_at = Instant::now();
            }
            update_sub_sig_state(inner, raw_sid, generation, st);
        }
        SignalingEvent::Disconnected { .. } => {
            update_sub_sig_state(inner, raw_sid, generation, VdoSignalingState::Disconnected);
        }
        SignalingEvent::Message(msg) => match msg {
            InboundSignalMessage::Description { route, payload } => {
                let Ok(decoded) =
                    decode_or_fail(inner, raw_sid, true, &session.password_mode, &payload)
                else {
                    return false;
                };
                if let Ok(wire_sdp) = serde_json::from_value::<WireSessionDescription>(decoded)
                    && wire_sdp.sdp_type.eq_ignore_ascii_case("offer")
                    && let Ok(rtc_sdp) = wire_to_rtc_sdp(&wire_sdp)
                {
                    let _ = session
                        .accept_offer(route.peer_uuid, rtc_sdp, route.session)
                        .await;
                }
            }
            InboundSignalMessage::Candidate { route, payload }
            | InboundSignalMessage::Candidates { route, payload } => {
                if payload.kind.as_deref() == Some("remote") {
                    return false;
                }
                let Ok(decoded) =
                    decode_or_fail(inner, raw_sid, true, &session.password_mode, &payload)
                else {
                    return false;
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
                        .add_ice_candidate(&route.peer_uuid, route.session.as_deref(), init)
                        .await;
                }
            }
            InboundSignalMessage::Bye { route } | InboundSignalMessage::Hangup { route } => {
                if session.matches_peer(&route.peer_uuid, route.session.as_deref()) {
                    let ic = Arc::clone(inner);
                    let sid = raw_sid.clone();
                    tokio::spawn(async move {
                        let _ = unsubscribe_with_reason_if_gen(
                            &ic,
                            &sid,
                            "peer bye".to_owned(),
                            Some(generation),
                        )
                        .await;
                    });
                    return true;
                }
            }
            InboundSignalMessage::VideoAddedToRoom { stream_id, .. }
            | InboundSignalMessage::SomeoneJoined {
                stream_id: Some(stream_id),
                ..
            } => {
                if allow_retry && stream_id == session.hashed_stream_id {
                    maybe_retry_play(session, signaling, last_retry_at, last_play_sent_at);
                }
            }
            InboundSignalMessage::Listing { streams, .. } => {
                if allow_retry
                    && last_play_sent_at.elapsed() >= LISTING_RETRY_COOLDOWN
                    && streams.iter().any(|s| s == &session.hashed_stream_id)
                {
                    maybe_retry_play(session, signaling, last_retry_at, last_play_sent_at);
                }
            }
            InboundSignalMessage::Alert { message } => {
                warn!(stream_id = %raw_sid, alert = %message, "VDO.ninja subscriber signaling alert");
            }
            _ => {}
        },
    }
    false
}

fn update_sub_sig_state(
    inner: &Arc<CoordinatorInner>,
    raw_sid: &str,
    generation: u64,
    state: VdoSignalingState,
) {
    {
        let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = guard.subscribers.get_mut(raw_sid)
            && entry.session.generation == generation
        {
            entry.signaling_state = state;
        }
    }
    inner.recompute_signaling_state();
}

fn maybe_retry_play(
    session: &ViewerSession,
    signaling: &SignalingClient,
    last_retry_at: &mut Option<Instant>,
    last_play_sent_at: &mut Instant,
) {
    if session.has_received_offer() {
        return;
    }
    let now = Instant::now();
    if last_retry_at.is_some_and(|t| now.duration_since(t) < RETRY_DEBOUNCE) {
        return;
    }
    *last_retry_at = Some(now);
    *last_play_sent_at = now;
    let _ = signaling.send(OutboundSignalMessage::Play {
        stream_id: session.hashed_stream_id.clone(),
    });
}
