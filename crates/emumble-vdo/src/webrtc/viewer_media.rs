//! Viewer `PeerConnectionEventHandler` callbacks dispatching tracks and data channels.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use rtc::peer_connection::state::{RTCIceConnectionState, RTCPeerConnectionState};
use rtc::rtp_transceiver::rtp_sender::RtpCodecKind;
use tokio::sync::{Notify, watch};
use tokio::task::JoinHandle;
use webrtc::data_channel::DataChannel;
use webrtc::media_stream::track_remote::TrackRemote;

use super::config::{codec_from_mime, ice_state_to_string};
use super::metrics::MediaStatsState;
use super::peer_common::{PeerCallbacks, send_ice_candidate, spawn_data_channel_loop};
use super::viewer::ViewerObserver;
use super::viewer_depacketize::{VideoTrackPumpArgs, pump_audio_track, pump_video_track};
use crate::protocol::sanitize::PasswordMode;
use crate::protocol::wire::{PeerRoute, WireIceCandidate};
use crate::signaling::SignalingClient;
use crate::traits::VdoVideoCodec;

pub(crate) struct ViewPeerCallbacks {
    pub peer_uuid: String,
    pub raw_stream_id: String,
    pub hashed_stream_id: String,
    pub password_mode: PasswordMode,
    pub signaling: SignalingClient,
    pub ice_tx: watch::Sender<RTCIceConnectionState>,
    pub observer: Arc<ViewerObserver>,
    pub dc_slot: Arc<Mutex<Option<Arc<dyn DataChannel>>>>,
    pub media_state: Arc<MediaStatsState>,
    pub cancel_rx: watch::Receiver<bool>,
    pub tasks: Arc<Mutex<Vec<JoinHandle<()>>>>,
    pub video_codec: Arc<Mutex<Option<VdoVideoCodec>>>,
    pub has_audio: Arc<AtomicBool>,
    pub connected: Arc<AtomicBool>,
    pub connected_notify: Arc<Notify>,
}

impl PeerCallbacks for ViewPeerCallbacks {
    fn on_ice_candidate(&self, candidate: WireIceCandidate) {
        let _ = send_ice_candidate(
            &self.signaling,
            PeerRoute {
                peer_uuid: self.peer_uuid.clone(),
                stream_id: Some(self.hashed_stream_id.clone()),
                session: None,
            },
            &candidate,
            &self.password_mode,
            "local",
        );
    }

    fn on_ice_state(&self, state: RTCIceConnectionState) {
        let _ = self.ice_tx.send(state);
        if matches!(
            state,
            RTCIceConnectionState::Failed | RTCIceConnectionState::Closed
        ) {
            (self.observer.on_peer_closed)(
                &self.raw_stream_id,
                format!("ice {}", ice_state_to_string(state)),
            );
        }
    }

    fn on_connection_state(&self, state: RTCPeerConnectionState) {
        if state == RTCPeerConnectionState::Connected {
            self.connected.store(true, Ordering::Release);
            self.connected_notify.notify_waiters();
            let codec = *self.video_codec.lock().unwrap_or_else(|e| e.into_inner());
            let audio = self.has_audio.load(Ordering::Acquire);
            (self.observer.on_active)(&self.raw_stream_id, &self.peer_uuid, codec, audio);
        } else if matches!(
            state,
            RTCPeerConnectionState::Failed | RTCPeerConnectionState::Closed
        ) {
            (self.observer.on_peer_closed)(&self.raw_stream_id, format!("peer connection {state}"));
        }
    }

    fn on_data_channel(&self, dc: Arc<dyn DataChannel>) {
        *self.dc_slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::clone(&dc));
        let obs = Arc::clone(&self.observer);
        let sid = self.raw_stream_id.clone();
        spawn_data_channel_loop(
            dc,
            true,
            Arc::new(move || (obs.on_peer_closed)(&sid, "remote bye".into())),
            self.cancel_rx.clone(),
        );
    }

    fn on_track(&self, track: Arc<dyn TrackRemote>) {
        let stream_id = self.raw_stream_id.clone();
        let peer_uuid = self.peer_uuid.clone();
        let observer = Arc::clone(&self.observer);
        let media_state = Arc::clone(&self.media_state);
        let mut cancel_rx = self.cancel_rx.clone();
        let video_codec_slot = Arc::clone(&self.video_codec);
        let has_audio_flag = Arc::clone(&self.has_audio);
        let connected = Arc::clone(&self.connected);
        let connected_notify = Arc::clone(&self.connected_notify);

        let handle = tokio::spawn(async move {
            let kind = track.kind().await;
            let media_ssrc = track.ssrcs().await.first().copied().unwrap_or(0);
            let mime = track
                .codec(media_ssrc)
                .await
                .map(|c| c.mime_type)
                .unwrap_or_default();

            if kind == RtpCodecKind::Video {
                let codec = codec_from_mime(&mime).unwrap_or(VdoVideoCodec::H264);
                *video_codec_slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(codec);
                let audio = has_audio_flag.load(Ordering::Acquire);
                (observer.on_active)(&stream_id, &peer_uuid, Some(codec), audio);
                pump_video_track(
                    VideoTrackPumpArgs {
                        track,
                        stream_id,
                        codec,
                        media_ssrc,
                        observer,
                        media_state,
                        connected,
                        connected_notify,
                    },
                    &mut cancel_rx,
                )
                .await;
            } else if kind == RtpCodecKind::Audio {
                has_audio_flag.store(true, Ordering::Release);
                let codec = *video_codec_slot.lock().unwrap_or_else(|e| e.into_inner());
                (observer.on_active)(&stream_id, &peer_uuid, codec, true);
                pump_audio_track(track, stream_id, observer, &mut cancel_rx).await;
            }
        });
        self.tasks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(handle);
    }
}
