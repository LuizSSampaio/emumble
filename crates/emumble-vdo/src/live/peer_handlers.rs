//! Background signaling event loops for room, publisher, and subscriber sockets.

mod publisher;
mod subscriber;

use std::sync::Arc;
use std::sync::atomic::Ordering;

use tokio::sync::broadcast;

use super::signal_dispatch::{
    handle_candidates, handle_description, handle_peer_bye, resolve_publisher,
};
use super::state::CoordinatorInner;
use crate::protocol::wire::InboundSignalMessage;
use crate::signaling::SignalingEvent;
use crate::traits::VdoSignalingState;

pub(crate) use self::publisher::spawn_publisher_signal_loop;
pub(crate) use self::subscriber::spawn_subscriber_signal_loop;

pub(crate) fn spawn_signaling_event_loop(
    inner: Arc<CoordinatorInner>,
    mut rx: broadcast::Receiver<SignalingEvent>,
    session_gen: u64,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(evt) => {
                    if inner.session_gen.load(Ordering::Acquire) != session_gen {
                        break;
                    }
                    handle_room_event(&inner, evt, session_gen).await;
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    })
}

async fn handle_room_event(inner: &Arc<CoordinatorInner>, evt: SignalingEvent, session_gen: u64) {
    match evt {
        SignalingEvent::StateChanged(st) => {
            inner
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .room_signaling_state = st;
            inner.recompute_signaling_state();
        }
        SignalingEvent::Disconnected { .. } => {
            if inner.session_gen.load(Ordering::Acquire) == session_gen {
                inner
                    .state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .room_signaling_state = VdoSignalingState::Disconnected;
                inner.recompute_signaling_state();
            }
        }
        SignalingEvent::Message(msg) => handle_shared_room_signal(inner, msg).await,
    }
}

async fn handle_shared_room_signal(inner: &Arc<CoordinatorInner>, msg: InboundSignalMessage) {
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
        _ => {}
    }
}
