//! Background signaling event loop dispatching inbound VDO.ninja wire messages.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use tokio::sync::broadcast;
use tokio::task::JoinHandle;

use super::VdoCoordinatorEvent;
use super::signal_dispatch::{
    handle_candidates, handle_description, handle_peer_bye, resolve_publisher,
};
use super::state::CoordinatorInner;
use crate::protocol::wire::{InboundSignalMessage, OutboundSignalMessage};
use crate::signaling::SignalingEvent;
use crate::traits::VdoSignalingState;

pub(crate) fn spawn_signaling_event_loop(
    inner: Arc<CoordinatorInner>,
    mut rx: broadcast::Receiver<SignalingEvent>,
    session_gen: u64,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(evt) => {
                    if inner.session_gen.load(Ordering::Acquire) != session_gen {
                        break;
                    }
                    handle_signaling_event(&inner, evt, session_gen).await;
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    })
}

async fn handle_signaling_event(
    inner: &Arc<CoordinatorInner>,
    evt: SignalingEvent,
    session_gen: u64,
) {
    match evt {
        SignalingEvent::StateChanged(st) => {
            inner
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .signaling_state = st;
            inner.emit(VdoCoordinatorEvent::SignalingStateChanged(st));
        }
        SignalingEvent::Disconnected { .. } => {
            if inner.session_gen.load(Ordering::Acquire) == session_gen {
                inner
                    .state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .signaling_state = VdoSignalingState::Disconnected;
                inner.emit(VdoCoordinatorEvent::SignalingStateChanged(
                    VdoSignalingState::Disconnected,
                ));
            }
        }
        SignalingEvent::Message(msg) => {
            handle_inbound_signal(inner, msg).await;
        }
    }
}

async fn handle_inbound_signal(inner: &Arc<CoordinatorInner>, msg: InboundSignalMessage) {
    match msg {
        InboundSignalMessage::OfferSdp { route } => {
            if let Some(pub_sess) = resolve_publisher(inner, route.stream_id.as_deref(), None) {
                let _ = pub_sess.add_viewer(route.peer_uuid).await;
            }
        }
        InboundSignalMessage::Play {
            peer_uuid: Some(peer_uuid),
            stream_id,
        } => {
            if let Some(pub_sess) = resolve_publisher(inner, stream_id.as_deref(), None) {
                let _ = pub_sess.add_viewer(peer_uuid).await;
            }
        }
        InboundSignalMessage::Description { route, payload } => {
            handle_description(inner, route, payload).await;
        }
        InboundSignalMessage::Candidate { route, payload }
        | InboundSignalMessage::Candidates { route, payload } => {
            handle_candidates(inner, route, payload).await;
        }
        InboundSignalMessage::Bye { route } | InboundSignalMessage::Hangup { route } => {
            handle_peer_bye(inner, route).await;
        }
        InboundSignalMessage::IceRestartRequest { route } => {
            if let Some(pub_sess) =
                resolve_publisher(inner, route.stream_id.as_deref(), Some(&route.peer_uuid))
            {
                let _ = pub_sess.restart_ice(&route.peer_uuid).await;
            }
        }
        InboundSignalMessage::VideoAddedToRoom { stream_id, .. } => {
            retry_pending_subscriber_play(inner, &stream_id);
        }
        InboundSignalMessage::Listing { streams, .. } => {
            for sid in streams {
                retry_pending_subscriber_play(inner, &sid);
            }
        }
        InboundSignalMessage::Error { message } => {
            if message.contains("not found") {
                mark_pending_retry(inner);
            }
        }
        InboundSignalMessage::JoinRoom { .. }
        | InboundSignalMessage::Play { .. }
        | InboundSignalMessage::SomeoneJoined { .. }
        | InboundSignalMessage::Alert { .. }
        | InboundSignalMessage::Unknown(_) => {}
    }
}

fn mark_pending_retry(inner: &Arc<CoordinatorInner>) {
    let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
    let pending: Vec<String> = guard
        .subscribers
        .iter()
        .filter(|(_, sess)| !sess.has_received_offer())
        .map(|(raw, _)| raw.clone())
        .collect();
    guard.pending_retry_subs.extend(pending);
}

fn retry_pending_subscriber_play(inner: &Arc<CoordinatorInner>, hashed_sid: &str) {
    let (sig, sid_to_play) = {
        let mut guard = inner.state.lock().unwrap_or_else(|e| e.into_inner());
        let raw = guard.hashed_to_raw_sub.get(hashed_sid).cloned();
        let needs_play = raw.as_ref().is_some_and(|r| {
            guard.pending_retry_subs.remove(r)
                && guard
                    .subscribers
                    .get(r)
                    .is_some_and(|s| !s.has_received_offer())
        });
        (
            guard.signaling.clone(),
            needs_play.then(|| hashed_sid.to_owned()),
        )
    };
    if let (Some(sig), Some(sid)) = (sig, sid_to_play) {
        let _ = sig.send(OutboundSignalMessage::Play { stream_id: sid });
    }
}
