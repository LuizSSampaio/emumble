//! Publisher local track creation, RTCP PLI/FIR listener, and non-blocking media writer.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bytes::Bytes;
use rtc::media::Sample;
use rtc::media_stream::MediaStreamTrack;
use rtc::peer_connection::state::{RTCIceConnectionState, RTCPeerConnectionState};
use rtc::rtcp::payload_feedbacks::full_intra_request::FullIntraRequest;
use rtc::rtcp::payload_feedbacks::picture_loss_indication::PictureLossIndication;
use rtc::rtp_transceiver::rtp_sender::{
    RTCRtpCodec, RTCRtpCodingParameters, RTCRtpEncodingParameters, RtpCodecKind,
};
use tokio::sync::{Notify, mpsc, watch};
use tokio::task::JoinHandle;
use webrtc::data_channel::DataChannel;
use webrtc::media_stream::Track;
use webrtc::media_stream::track_local::static_sample::TrackLocalStaticSample;
use webrtc::media_stream::track_local::{TrackLocal, TrackLocalEvent};
use webrtc::peer_connection::PeerConnection;
use webrtc::rtp_transceiver::RtpSender;

use super::config::ice_state_to_string;
use super::peer_common::{
    PeerCallbacks, is_terminal_ice_state, is_terminal_peer_state, send_publisher_ice_candidate,
    wait_ready_or_cancel,
};
use super::publisher::PublisherObserver;
use crate::live::VdoKeyframeRequestSink;
use crate::protocol::sanitize::PasswordMode;
use crate::protocol::wire::WireIceCandidate;
use crate::signaling::SignalingClient;
use crate::traits::VdoError;

pub(crate) struct PubPeerCallbacks {
    pub peer_uuid: String,
    pub session_id: String,
    pub raw_stream_id: String,
    pub hashed_stream_id: String,
    pub password_mode: PasswordMode,
    pub signaling: SignalingClient,
    pub ice_tx: watch::Sender<RTCIceConnectionState>,
    pub observer: Arc<PublisherObserver>,
}

impl PeerCallbacks for PubPeerCallbacks {
    fn on_ice_candidate(&self, candidate: WireIceCandidate) {
        send_publisher_ice_candidate(
            &self.signaling,
            &self.peer_uuid,
            &self.hashed_stream_id,
            Some(&self.session_id),
            &self.password_mode,
            &candidate,
        );
    }

    fn on_ice_state(&self, state: RTCIceConnectionState) {
        let _ = self.ice_tx.send(state);
        if is_terminal_ice_state(state) {
            (self.observer.on_peer_closed)(
                &self.raw_stream_id,
                &self.peer_uuid,
                format!("ice {}", ice_state_to_string(state)),
            );
        }
    }

    fn on_connection_state(&self, state: RTCPeerConnectionState) {
        if state == RTCPeerConnectionState::Connected {
            if let Some(sink) = self
                .observer
                .keyframe_sink
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone()
            {
                sink.on_keyframe_requested(&self.raw_stream_id);
            }
        } else if is_terminal_peer_state(state) {
            (self.observer.on_peer_closed)(
                &self.raw_stream_id,
                &self.peer_uuid,
                format!("peer connection {state}"),
            );
        }
    }

    fn on_data_channel(&self, _dc: Arc<dyn DataChannel>) {}
    fn on_track(&self, _track: Arc<dyn webrtc::media_stream::track_remote::TrackRemote>) {}
}

fn random_ssrc() -> u32 {
    let mut buf = [0u8; 4];
    let _ = aws_lc_rs::rand::fill(&mut buf);
    u32::from_ne_bytes(buf).max(1)
}

pub(crate) async fn add_sample_track(
    pc: &Arc<dyn PeerConnection>,
    stream_id: &str,
    peer_uuid: &str,
    kind: RtpCodecKind,
    codec: RTCRtpCodec,
) -> Result<(Arc<TrackLocalStaticSample>, Arc<dyn RtpSender>), VdoError> {
    let tag = if kind == RtpCodecKind::Video {
        "video"
    } else {
        "audio"
    };
    let track = Arc::new(
        TrackLocalStaticSample::new(
            Instant::now(),
            MediaStreamTrack::new(
                stream_id.to_owned(),
                format!("{stream_id}-{tag}-{peer_uuid}"),
                format!("{stream_id}-{tag}"),
                kind,
                vec![RTCRtpEncodingParameters {
                    rtp_coding_parameters: RTCRtpCodingParameters {
                        ssrc: Some(random_ssrc()),
                        ..Default::default()
                    },
                    codec,
                    ..Default::default()
                }],
            ),
        )
        .map_err(|e| VdoError::Validation(format!("create {tag} TrackLocalStaticSample: {e}")))?,
    );
    let sender = pc
        .add_track(Arc::clone(&track) as Arc<dyn TrackLocal>)
        .await
        .map_err(|e| VdoError::Validation(format!("add {tag} track failed: {e}")))?;
    Ok((track, sender))
}

pub(crate) fn spawn_rtcp_pli_listener(
    track: Arc<TrackLocalStaticSample>,
    stream_id: String,
    keyframe_sink: Arc<Mutex<Option<Arc<dyn VdoKeyframeRequestSink>>>>,
    mut cancel_rx: watch::Receiver<bool>,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = cancel_rx.changed() => {
                    if *cancel_rx.borrow() {
                        break;
                    }
                }
                evt = track.poll() => match evt {
                    Some(TrackLocalEvent::OnRtcpPacket(packets)) => {
                        let wants_kf = packets.iter().any(|pkt| {
                            let a = pkt.as_any();
                            a.is::<PictureLossIndication>() || a.is::<FullIntraRequest>()
                        });
                        if wants_kf
                            && let Some(sink) = keyframe_sink.lock().unwrap_or_else(|e| e.into_inner()).clone()
                        {
                            sink.on_keyframe_requested(&stream_id);
                        }
                    }
                    None => break,
                    _ => {}
                }
            }
        }
    })
}

pub(crate) struct MediaWriterArgs {
    pub video_track: Arc<TrackLocalStaticSample>,
    pub video_sender: Arc<dyn RtpSender>,
    pub audio_pair: Option<(Arc<TrackLocalStaticSample>, Arc<dyn RtpSender>)>,
    pub video_rx: mpsc::Receiver<(Bytes, Duration)>,
    pub audio_rx: mpsc::Receiver<(Bytes, Duration)>,
    pub ready: Arc<Notify>,
    pub is_ready: Arc<AtomicBool>,
}

pub(crate) fn spawn_media_writer(
    args: MediaWriterArgs,
    mut cancel_rx: watch::Receiver<bool>,
) -> JoinHandle<()> {
    let MediaWriterArgs {
        video_track,
        video_sender,
        audio_pair,
        mut video_rx,
        mut audio_rx,
        ready,
        is_ready,
    } = args;
    tokio::spawn(async move {
        if !wait_ready_or_cancel(&ready, &is_ready, &mut cancel_rx).await {
            return;
        }
        let video_ssrc = video_track.ssrcs().await.first().copied().unwrap_or(1);
        let video_pt = video_sender
            .get_parameters()
            .await
            .ok()
            .and_then(|p| p.rtp_parameters.codecs.first().map(|c| c.payload_type))
            .unwrap_or(96);
        let audio_info = match &audio_pair {
            Some((t, s)) => Some((
                Arc::clone(t),
                t.ssrcs().await.first().copied().unwrap_or(2),
                s.get_parameters()
                    .await
                    .ok()
                    .and_then(|p| p.rtp_parameters.codecs.first().map(|c| c.payload_type))
                    .unwrap_or(111),
            )),
            None => None,
        };

        loop {
            tokio::select! {
                _ = cancel_rx.changed() => {
                    if *cancel_rx.borrow() {
                        break;
                    }
                }
                item = video_rx.recv() => {
                    let Some((data, duration)) = item else { break };
                    let sample = Sample { data, duration, ..Sample::new(Instant::now()) };
                    let _ = video_track.sample_writer(video_ssrc, video_pt).write_sample(&sample).await;
                }
                item = audio_rx.recv(), if audio_info.is_some() => {
                    let Some((data, duration)) = item else { break };
                    if let Some((ref track, ssrc, pt)) = audio_info {
                        let sample = Sample { data, duration, ..Sample::new(Instant::now()) };
                        let _ = track.sample_writer(ssrc, pt).write_sample(&sample).await;
                    }
                }
            }
        }
    })
}
