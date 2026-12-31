//! Per-peer WebRTC inbound viewer connection setup and teardown.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use rtc::peer_connection::sdp::RTCSessionDescription;
use rtc::peer_connection::state::RTCIceConnectionState;
use tokio::sync::{Notify, watch};
use tokio::task::JoinHandle;
use webrtc::data_channel::DataChannel;
use webrtc::peer_connection::PeerConnection;

use super::config::WebRtcPeerConfig;
use super::metrics::{MediaStatsState, StatsDirection, spawn_metrics_sampler};
use super::peer_common::{
    RemoteIceBuffer, close_peer, create_peer_connection, send_sdp_description,
};
use super::viewer::ViewerObserver;
use super::viewer_media::ViewPeerCallbacks;
use crate::protocol::sanitize::PasswordMode;
use crate::protocol::wire::PeerRoute;
use crate::signaling::SignalingClient;
use crate::traits::VdoError;

pub(crate) struct ViewerPeerArgs<'a> {
    pub peer_uuid: String,
    pub session_id: Option<String>,
    pub raw_stream_id: String,
    pub hashed_stream_id: String,
    pub password_mode: PasswordMode,
    pub peer_cfg: &'a WebRtcPeerConfig,
    pub signaling: SignalingClient,
    pub observer: Arc<ViewerObserver>,
    pub offer: RTCSessionDescription,
}

pub(crate) struct ViewerPeer {
    pub peer_uuid: String,
    pub session_id: Option<String>,
    hashed_stream_id: String,
    password_mode: PasswordMode,
    signaling: SignalingClient,
    pub pc: Arc<dyn PeerConnection>,
    pub ice_buffer: RemoteIceBuffer,
    dc_slot: Arc<Mutex<Option<Arc<dyn DataChannel>>>>,
    pli_notify: Arc<Notify>,
    cancel_tx: watch::Sender<bool>,
    tasks: Arc<Mutex<Vec<JoinHandle<()>>>>,
    closed: AtomicBool,
}

impl ViewerPeer {
    pub async fn prepare(args: ViewerPeerArgs<'_>) -> Result<Arc<Self>, VdoError> {
        let ViewerPeerArgs {
            peer_uuid,
            session_id,
            raw_stream_id,
            hashed_stream_id,
            password_mode,
            peer_cfg,
            signaling,
            observer,
            offer,
        } = args;
        let (cancel_tx, cancel_rx) = watch::channel(false);
        let (ice_tx, ice_rx) = watch::channel(RTCIceConnectionState::New);
        let dc_slot: Arc<Mutex<Option<Arc<dyn DataChannel>>>> = Arc::new(Mutex::new(None));
        let media_state = Arc::new(MediaStatsState::default());
        let tasks = Arc::new(Mutex::new(Vec::new()));
        let pli_notify = Arc::new(Notify::new());

        let callbacks = Arc::new(ViewPeerCallbacks {
            peer_uuid: peer_uuid.clone(),
            session_id: session_id.clone(),
            raw_stream_id: raw_stream_id.clone(),
            hashed_stream_id: hashed_stream_id.clone(),
            password_mode: password_mode.clone(),
            signaling: signaling.clone(),
            ice_tx,
            observer: Arc::clone(&observer),
            dc_slot: Arc::clone(&dc_slot),
            media_state: Arc::clone(&media_state),
            cancel_rx: cancel_rx.clone(),
            tasks: Arc::clone(&tasks),
            video_codec: Arc::new(Mutex::new(None)),
            has_audio: Arc::new(AtomicBool::new(false)),
            connected: Arc::new(AtomicBool::new(false)),
            connected_notify: Arc::new(Notify::new()),
            pli_notify: Arc::clone(&pli_notify),
        });

        let pc = create_peer_connection(peer_cfg, None, true, callbacks).await?;
        let ice_buffer = RemoteIceBuffer::new();
        pc.set_remote_description(offer)
            .await
            .map_err(|e| VdoError::Validation(format!("viewer set_remote_description: {e}")))?;
        ice_buffer.mark_remote_desc_set(&pc).await?;

        let obs_metrics = Arc::clone(&observer);
        let sid_metrics = raw_stream_id;
        let metrics_handle = spawn_metrics_sampler(
            Arc::clone(&pc),
            StatsDirection::Subscribe,
            media_state,
            ice_rx,
            cancel_rx,
            move |metrics, ice_state| (obs_metrics.on_metrics)(&sid_metrics, metrics, ice_state),
        );
        tasks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(metrics_handle);

        Ok(Arc::new(Self {
            peer_uuid,
            session_id,
            hashed_stream_id,
            password_mode,
            signaling,
            pc,
            ice_buffer,
            dc_slot,
            pli_notify,
            cancel_tx,
            tasks,
            closed: AtomicBool::new(false),
        }))
    }

    pub fn matches_session(&self, incoming_session: Option<&str>) -> bool {
        match (self.session_id.as_deref(), incoming_session) {
            (Some(expected), Some(actual)) => expected == actual,
            _ => true,
        }
    }

    pub fn request_keyframe(&self) {
        self.pli_notify.notify_one();
    }

    pub async fn send_answer(&self) -> Result<(), VdoError> {
        let answer = self
            .pc
            .create_answer(None)
            .await
            .map_err(|e| VdoError::Validation(format!("viewer create_answer: {e}")))?;
        self.pc
            .set_local_description(answer.clone())
            .await
            .map_err(|e| VdoError::Validation(format!("viewer set_local_description: {e}")))?;
        let route = PeerRoute {
            peer_uuid: self.peer_uuid.clone(),
            stream_id: Some(self.hashed_stream_id.clone()),
            session: self.session_id.clone(),
        };
        send_sdp_description(&self.signaling, route, &answer, &self.password_mode)
    }

    pub async fn close(&self) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        let _ = self.cancel_tx.send(true);
        self.pli_notify.notify_waiters();
        close_peer(&self.pc, &self.dc_slot, &self.tasks).await;
    }
}
