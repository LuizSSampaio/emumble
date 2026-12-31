//! ICE candidate buffering, encrypted SDP/ICE signaling, and data channel loop helpers.

use std::sync::Arc;
use std::sync::Mutex;

use rtc::peer_connection::sdp::{RTCSdpType, RTCSessionDescription};
use rtc::peer_connection::transport::RTCIceCandidateInit;
use serde_json::{Value, json};
use tokio::sync::{Notify, watch};
use webrtc::data_channel::{DataChannel, DataChannelEvent};
use webrtc::peer_connection::PeerConnection;

use crate::protocol::crypto::encode_peer_payload;
use crate::protocol::sanitize::{DEFAULT_SALT, PasswordMode};
use crate::protocol::wire::{OutboundSignalMessage, PeerPayload, PeerRoute, WireIceCandidate};
use crate::signaling::SignalingClient;
use crate::traits::VdoError;

/// Buffers inbound ICE candidates until `set_remote_description` completes.
#[derive(Default)]
pub struct RemoteIceBuffer {
    inner: Mutex<(bool, Vec<RTCIceCandidateInit>)>,
}

impl RemoteIceBuffer {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn push_or_apply(
        &self,
        pc: &Arc<dyn PeerConnection>,
        cand: RTCIceCandidateInit,
    ) -> Result<(), VdoError> {
        let ready = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if !guard.0 {
                guard.1.push(cand);
                return Ok(());
            }
            guard.0
        };
        if ready {
            pc.add_ice_candidate(cand)
                .await
                .map_err(|e| VdoError::Validation(format!("add_ice_candidate failed: {e}")))?;
        }
        Ok(())
    }

    pub async fn mark_remote_desc_set(&self, pc: &Arc<dyn PeerConnection>) -> Result<(), VdoError> {
        let pending = {
            let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            guard.0 = true;
            std::mem::take(&mut guard.1)
        };
        for cand in pending {
            pc.add_ice_candidate(cand)
                .await
                .map_err(|e| VdoError::Validation(format!("add_ice_candidate failed: {e}")))?;
        }
        Ok(())
    }
}

/// Generates an 8-character `[0-9a-z]` VDO.ninja peer connection session ID.
pub fn generate_session_id() -> String {
    const ALPHABET: &[u8; 36] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut bytes = [0u8; 8];
    if aws_lc_rs::rand::fill(&mut bytes).is_err() {
        return "sess0001".to_owned();
    }
    bytes
        .into_iter()
        .map(|b| ALPHABET[(b as usize) % ALPHABET.len()] as char)
        .collect()
}

/// Encrypts and transmits an SDP description over `SignalingClient`.
pub fn send_sdp_description(
    signaling: &SignalingClient,
    route: PeerRoute,
    desc: &RTCSessionDescription,
    mode: &PasswordMode,
) -> Result<(), VdoError> {
    let sdp_type = match desc.sdp_type {
        RTCSdpType::Offer => "offer",
        RTCSdpType::Answer => "answer",
        _ => "offer",
    };
    let val = json!({ "type": sdp_type, "sdp": desc.sdp });
    let (data, vector) = encode_peer_payload(&val, mode, DEFAULT_SALT)?;
    signaling.send(OutboundSignalMessage::Description {
        route,
        payload: PeerPayload {
            data,
            vector,
            kind: None,
        },
    })
}

/// Encrypts and transmits an ICE candidate over `SignalingClient`.
pub fn send_ice_candidate(
    signaling: &SignalingClient,
    route: PeerRoute,
    candidate: &WireIceCandidate,
    mode: &PasswordMode,
    kind: &str,
) -> Result<(), VdoError> {
    let val = serde_json::to_value(candidate)
        .map_err(|e| VdoError::Validation(format!("serialize ICE candidate failed: {e}")))?;
    let (data, vector) = encode_peer_payload(&val, mode, DEFAULT_SALT)?;
    signaling.send(OutboundSignalMessage::Candidate {
        route,
        payload: PeerPayload {
            data,
            vector,
            kind: Some(kind.to_owned()),
        },
    })
}

/// Sends a publisher ICE candidate (`type: "local"`) to a viewer peer.
pub fn send_publisher_ice_candidate(
    signaling: &SignalingClient,
    peer_uuid: &str,
    hashed_stream_id: &str,
    session_id: Option<&str>,
    mode: &PasswordMode,
    candidate: &WireIceCandidate,
) {
    let _ = send_ice_candidate(
        signaling,
        PeerRoute {
            peer_uuid: peer_uuid.to_owned(),
            stream_id: Some(hashed_stream_id.to_owned()),
            session: session_id.map(str::to_owned),
        },
        candidate,
        mode,
        "local",
    );
}

/// Sends a viewer ICE candidate (`type: "remote"`) to a publisher peer.
pub fn send_viewer_ice_candidate(
    signaling: &SignalingClient,
    peer_uuid: &str,
    hashed_stream_id: &str,
    session_id: Option<&str>,
    mode: &PasswordMode,
    candidate: &WireIceCandidate,
) {
    let _ = send_ice_candidate(
        signaling,
        PeerRoute {
            peer_uuid: peer_uuid.to_owned(),
            stream_id: Some(hashed_stream_id.to_owned()),
            session: session_id.map(str::to_owned),
        },
        candidate,
        mode,
        "remote",
    );
}

/// Sends a local ICE candidate for the peer's hashed stream route, ignoring transport failures.
pub fn send_local_ice_candidate(
    signaling: &SignalingClient,
    peer_uuid: &str,
    hashed_stream_id: &str,
    mode: &PasswordMode,
    candidate: &WireIceCandidate,
) {
    send_publisher_ice_candidate(
        signaling,
        peer_uuid,
        hashed_stream_id,
        None,
        mode,
        candidate,
    );
}

/// Drives a `"sendChannel"` data channel: sends VDO.ninja `"info"` on open and reports `"bye"`.
pub fn spawn_data_channel_loop(
    dc: Arc<dyn DataChannel>,
    has_audio: bool,
    on_bye: Arc<dyn Fn() + Send + Sync>,
    mut cancel_rx: watch::Receiver<bool>,
) {
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = cancel_rx.changed() => {
                    if *cancel_rx.borrow() {
                        break;
                    }
                }
                evt = dc.poll() => match evt {
                    Some(DataChannelEvent::OnOpen) => {
                        let info = json!({
                            "info": {
                                "audio": has_audio,
                                "video": true,
                                "downloads": false,
                                "allowresources": false,
                            }
                        });
                        let _ = dc.send_text(&info.to_string()).await;
                    }
                    Some(DataChannelEvent::OnMessage(msg)) => {
                        if msg.is_string
                            && let Ok(val) = serde_json::from_slice::<Value>(&msg.data)
                            && val.get("bye").and_then(Value::as_bool) == Some(true)
                        {
                            on_bye();
                            break;
                        }
                    }
                    Some(DataChannelEvent::OnClose | DataChannelEvent::OnError) | None => break,
                    _ => {}
                }
            }
        }
    });
}

/// Sends `{"bye": true}` on `dc` best-effort before closing.
pub async fn send_dc_bye_and_close(dc: Option<Arc<dyn DataChannel>>, pc: Arc<dyn PeerConnection>) {
    if let Some(ch) = dc {
        let _ = ch.send_text(r#"{"bye":true}"#).await;
    }
    let _ = pc.close().await;
}

/// Waits until `ready` is notified or `cancel_rx` turns `true`.
pub async fn wait_ready_or_cancel(
    ready: &Notify,
    is_ready: &std::sync::atomic::AtomicBool,
    cancel_rx: &mut watch::Receiver<bool>,
) -> bool {
    if is_ready.load(std::sync::atomic::Ordering::Acquire) {
        return true;
    }
    loop {
        if *cancel_rx.borrow() {
            return false;
        }
        if is_ready.load(std::sync::atomic::Ordering::Acquire) {
            return true;
        }
        tokio::select! {
            _ = ready.notified() => return !*cancel_rx.borrow(),
            _ = cancel_rx.changed() => {
                if *cancel_rx.borrow() {
                    return false;
                }
            }
        }
    }
}
