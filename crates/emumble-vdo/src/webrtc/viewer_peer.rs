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
    RemoteIceBuffer, create_peer_connection, send_dc_bye_and_close, send_sdp_description,
};
use super::viewer::ViewerObserver;
use super::viewer_media::ViewPeerCallbacks;
use crate::protocol::sanitize::PasswordMode;
use crate::protocol::wire::PeerRoute;
use crate::signaling::SignalingClient;
use crate::traits::VdoError;

pub(crate) struct ViewerPeerArgs<'a> {
    pub peer_uuid: String,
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
    pub pc: Arc<dyn PeerConnection>,
    pub ice_buffer: RemoteIceBuffer,
    dc_slot: Arc<Mutex<Option<Arc<dyn DataChannel>>>>,
    cancel_tx: watch::Sender<bool>,
    tasks: Mutex<Vec<JoinHandle<()>>>,
    closed: AtomicBool,
}

impl ViewerPeer {
    pub async fn start(args: ViewerPeerArgs<'_>) -> Result<Arc<Self>, VdoError> {
        let ViewerPeerArgs {
            peer_uuid,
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

        let callbacks = Arc::new(ViewPeerCallbacks {
            peer_uuid: peer_uuid.clone(),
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
        });

        let pc = create_peer_connection(peer_cfg, None, true, callbacks).await?;
        let ice_buffer = RemoteIceBuffer::new();

        pc.set_remote_description(offer)
            .await
            .map_err(|e| VdoError::Validation(format!("viewer set_remote_description: {e}")))?;
        ice_buffer.mark_remote_desc_set(&pc).await?;
        let answer = pc
            .create_answer(None)
            .await
            .map_err(|e| VdoError::Validation(format!("viewer create_answer: {e}")))?;
        pc.set_local_description(answer.clone())
            .await
            .map_err(|e| VdoError::Validation(format!("viewer set_local_description: {e}")))?;
        let route = PeerRoute {
            peer_uuid: peer_uuid.clone(),
            stream_id: Some(hashed_stream_id),
            session: None,
        };
        send_sdp_description(&signaling, route, &answer, &password_mode)?;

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
        let mut collected: Vec<JoinHandle<()>> = tasks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
            .collect();
        collected.push(metrics_handle);

        Ok(Arc::new(Self {
            peer_uuid,
            pc,
            ice_buffer,
            dc_slot,
            cancel_tx,
            tasks: Mutex::new(collected),
            closed: AtomicBool::new(false),
        }))
    }

    pub async fn close(&self) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        let _ = self.cancel_tx.send(true);
        let dc = self
            .dc_slot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        send_dc_bye_and_close(dc, Arc::clone(&self.pc)).await;
        for h in self
            .tasks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
        {
            h.abort();
        }
    }
}
