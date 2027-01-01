//! Per-viewer publisher `PeerConnection` lifecycle and ICE/SDP signaling callbacks.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use rtc::peer_connection::configuration::RTCOfferOptions;
use rtc::peer_connection::sdp::RTCSessionDescription;
use rtc::peer_connection::state::RTCIceConnectionState;
use rtc::peer_connection::transport::RTCIceCandidateInit;
use rtc::rtp_transceiver::rtp_sender::RtpCodecKind;
use tokio::sync::{Notify, mpsc, watch};
use tokio::task::JoinHandle;
use webrtc::data_channel::DataChannel;
use webrtc::peer_connection::PeerConnection;

use super::config::{WebRtcPeerConfig, opus_codec_spec, video_codec_spec};
use super::metrics::{MediaStatsState, StatsDirection, spawn_metrics_sampler};
use super::peer_common::{
    RemoteIceBuffer, close_peer, create_peer_connection, generate_session_id, send_sdp_description,
    spawn_data_channel_loop,
};
use super::publisher::PublisherObserver;
use super::publisher_tracks::{
    PubPeerCallbacks, add_sample_track, spawn_media_writer, spawn_rtcp_pli_listener,
};
use crate::protocol::sanitize::PasswordMode;
use crate::protocol::wire::PeerRoute;
use crate::signaling::SignalingClient;
use crate::traits::{VdoError, VdoVideoCodec};

const MEDIA_QUEUE_CAP: usize = 32;

pub(crate) struct PublisherPeer {
    peer_uuid: String,
    session_id: String,
    hashed_stream_id: String,
    password_mode: PasswordMode,
    pc: Arc<dyn PeerConnection>,
    signaling: SignalingClient,
    ice_buffer: RemoteIceBuffer,
    ready: Arc<Notify>,
    is_ready: Arc<AtomicBool>,
    video_tx: mpsc::Sender<(Bytes, Duration)>,
    audio_tx: mpsc::Sender<(Bytes, Duration)>,
    dc_slot: Arc<Mutex<Option<Arc<dyn DataChannel>>>>,
    media_state: Arc<MediaStatsState>,
    cancel_tx: watch::Sender<bool>,
    tasks: Mutex<Vec<JoinHandle<()>>>,
    closed: AtomicBool,
}

pub(crate) struct PublisherPeerArgs<'a> {
    pub peer_uuid: String,
    pub raw_stream_id: String,
    pub hashed_stream_id: String,
    pub video_codec: VdoVideoCodec,
    pub has_audio: bool,
    pub password_mode: PasswordMode,
    pub peer_cfg: &'a WebRtcPeerConfig,
    pub signaling: SignalingClient,
    pub observer: Arc<PublisherObserver>,
}

impl PublisherPeer {
    pub async fn prepare(args: PublisherPeerArgs<'_>) -> Result<Arc<Self>, VdoError> {
        let PublisherPeerArgs {
            peer_uuid,
            raw_stream_id,
            hashed_stream_id,
            video_codec,
            has_audio,
            password_mode,
            peer_cfg,
            signaling,
            observer,
        } = args;
        let session_id = generate_session_id();
        let (cancel_tx, cancel_rx) = watch::channel(false);
        let (ice_tx, ice_rx) = watch::channel(RTCIceConnectionState::New);
        let dc_slot: Arc<Mutex<Option<Arc<dyn DataChannel>>>> = Arc::new(Mutex::new(None));
        let media_state = Arc::new(MediaStatsState::default());

        let callbacks = Arc::new(PubPeerCallbacks {
            peer_uuid: peer_uuid.clone(),
            session_id: session_id.clone(),
            raw_stream_id: raw_stream_id.clone(),
            hashed_stream_id: hashed_stream_id.clone(),
            password_mode: password_mode.clone(),
            signaling: signaling.clone(),
            ice_tx,
            observer: Arc::clone(&observer),
        });
        let pc = create_peer_connection(peer_cfg, Some(video_codec), has_audio, callbacks).await?;

        let (video_track, video_sender) = add_sample_track(
            &pc,
            &raw_stream_id,
            &peer_uuid,
            RtpCodecKind::Video,
            video_codec_spec(video_codec).rtp_codec,
        )
        .await?;
        let audio_pair = if has_audio {
            Some(
                add_sample_track(
                    &pc,
                    &raw_stream_id,
                    &peer_uuid,
                    RtpCodecKind::Audio,
                    opus_codec_spec().rtp_codec,
                )
                .await?,
            )
        } else {
            None
        };

        let dc = pc
            .create_data_channel("sendChannel", None)
            .await
            .map_err(|e| VdoError::Validation(format!("create_data_channel failed: {e}")))?;
        *dc_slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::clone(&dc));
        let bye_obs = Arc::clone(&observer);
        let bye_sid = raw_stream_id.clone();
        let bye_peer = peer_uuid.clone();
        spawn_data_channel_loop(
            dc,
            has_audio,
            Arc::new(move || (bye_obs.on_peer_closed)(&bye_sid, &bye_peer, "remote bye".into())),
            cancel_rx.clone(),
        );

        let (video_tx, video_rx) = mpsc::channel(MEDIA_QUEUE_CAP);
        let (audio_tx, audio_rx) = mpsc::channel(MEDIA_QUEUE_CAP);
        let ready = Arc::new(Notify::new());
        let is_ready = Arc::new(AtomicBool::new(false));
        let obs_metrics = Arc::clone(&observer);
        let sid_metrics = raw_stream_id.clone();

        let tasks = vec![
            spawn_rtcp_pli_listener(
                video_track.clone(),
                raw_stream_id,
                Arc::clone(&observer.keyframe_sink),
                cancel_rx.clone(),
            ),
            spawn_media_writer(
                super::publisher_tracks::MediaWriterArgs {
                    video_track,
                    video_sender,
                    audio_pair,
                    video_rx,
                    audio_rx,
                    ready: Arc::clone(&ready),
                    is_ready: Arc::clone(&is_ready),
                },
                cancel_rx.clone(),
            ),
            spawn_metrics_sampler(
                Arc::clone(&pc),
                StatsDirection::Publish,
                Arc::clone(&media_state),
                ice_rx,
                cancel_rx,
                move |metrics, ice_state| {
                    (obs_metrics.on_metrics)(&sid_metrics, metrics, ice_state)
                },
            ),
        ];

        Ok(Arc::new(Self {
            peer_uuid,
            session_id,
            hashed_stream_id,
            password_mode,
            pc,
            signaling,
            ice_buffer: RemoteIceBuffer::new(),
            ready,
            is_ready,
            video_tx,
            audio_tx,
            dc_slot,
            media_state,
            cancel_tx,
            tasks: Mutex::new(tasks),
            closed: AtomicBool::new(false),
        }))
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    pub fn matches_session(&self, incoming_session: Option<&str>) -> bool {
        incoming_session.is_none_or(|s| s == self.session_id)
    }

    pub async fn send_offer(&self) -> Result<(), VdoError> {
        let offer = self
            .pc
            .create_offer(None)
            .await
            .map_err(|e| VdoError::Validation(format!("create_offer failed: {e}")))?;
        self.pc
            .set_local_description(offer.clone())
            .await
            .map_err(|e| VdoError::Validation(format!("set_local_description failed: {e}")))?;
        let route = PeerRoute {
            peer_uuid: self.peer_uuid.clone(),
            stream_id: Some(self.hashed_stream_id.clone()),
            session: Some(self.session_id.clone()),
        };
        send_sdp_description(&self.signaling, route, &offer, &self.password_mode)
    }

    pub fn push_video(&self, data: Bytes, duration: Duration, width: u32, height: u32) {
        self.media_state.record_video_frame(width, height);
        let _ = self.video_tx.try_send((data, duration));
    }

    pub fn push_audio(&self, data: Bytes, duration: Duration) {
        let _ = self.audio_tx.try_send((data, duration));
    }

    pub async fn apply_answer(
        &self,
        sdp: RTCSessionDescription,
        incoming_session: Option<&str>,
    ) -> Result<bool, VdoError> {
        if !self.matches_session(incoming_session) {
            return Ok(false);
        }
        self.pc
            .set_remote_description(sdp)
            .await
            .map_err(|e| VdoError::Validation(format!("set_remote_description failed: {e}")))?;
        self.ice_buffer.mark_remote_desc_set(&self.pc).await?;
        self.is_ready.store(true, Ordering::Release);
        self.ready.notify_waiters();
        Ok(true)
    }

    pub async fn add_ice_candidate(
        &self,
        cand: RTCIceCandidateInit,
        incoming_session: Option<&str>,
    ) -> Result<(), VdoError> {
        if !self.matches_session(incoming_session) {
            return Ok(());
        }
        self.ice_buffer.push_or_apply(&self.pc, cand).await
    }

    pub async fn restart_ice(&self) -> Result<(), VdoError> {
        let offer = self
            .pc
            .create_offer(Some(RTCOfferOptions { ice_restart: true }))
            .await
            .map_err(|e| VdoError::Validation(format!("ice restart create_offer failed: {e}")))?;
        self.pc
            .set_local_description(offer.clone())
            .await
            .map_err(|e| VdoError::Validation(format!("ice restart set_local failed: {e}")))?;
        let route = PeerRoute {
            peer_uuid: self.peer_uuid.clone(),
            stream_id: Some(self.hashed_stream_id.clone()),
            session: Some(self.session_id.clone()),
        };
        send_sdp_description(&self.signaling, route, &offer, &self.password_mode)
    }

    pub async fn close(&self) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        let _ = self.cancel_tx.send(true);
        self.ready.notify_waiters();
        close_peer(&self.pc, &self.dc_slot, &self.tasks).await;
    }
}
