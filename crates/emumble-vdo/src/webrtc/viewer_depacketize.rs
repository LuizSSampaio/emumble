//! Inbound RTP depacketization (`SampleBuilder`), Opus forwarding, and PLI feedback.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rtc::media::io::sample_builder::SampleBuilder;
use rtc::rtcp::payload_feedbacks::picture_loss_indication::PictureLossIndication;
use rtc::rtp::codec::av1::Av1Depacketizer;
use rtc::rtp::codec::h264::H264Packet;
use rtc::rtp::codec::opus::OpusPacket;
use rtc::rtp::codec::vp8::Vp8Packet;
use rtc::rtp::codec::vp9::Vp9Packet;
use rtc::rtp::packetizer::Depacketizer;
use tokio::sync::{Notify, watch};
use webrtc::media_stream::track_remote::{TrackRemote, TrackRemoteEvent};

use super::metrics::MediaStatsState;
use super::viewer::ViewerObserver;
use crate::live::{VdoInboundAudioPacket, VdoInboundVideoPacket};
use crate::traits::VdoVideoCodec;

const SAMPLE_BUILDER_MAX_LATE: u16 = 256;
const SAMPLE_BUILDER_MAX_DELAY: Duration = Duration::from_millis(200);
const PLI_GAP_COOLDOWN: Duration = Duration::from_millis(250);
const PLI_KEYFRAME_RETRY: Duration = Duration::from_millis(500);

enum CodecSampleBuilder {
    H264(SampleBuilder<H264Packet>),
    Vp8(SampleBuilder<Vp8Packet>),
    Vp9(SampleBuilder<Vp9Packet>),
    Av1(SampleBuilder<Av1Depacketizer>),
}

impl CodecSampleBuilder {
    fn new(codec: VdoVideoCodec) -> Self {
        match codec {
            VdoVideoCodec::H264 => Self::H264(
                SampleBuilder::new(SAMPLE_BUILDER_MAX_LATE, H264Packet::default(), 90_000)
                    .with_max_time_delay(SAMPLE_BUILDER_MAX_DELAY),
            ),
            VdoVideoCodec::Vp8 => Self::Vp8(
                SampleBuilder::new(SAMPLE_BUILDER_MAX_LATE, Vp8Packet::default(), 90_000)
                    .with_max_time_delay(SAMPLE_BUILDER_MAX_DELAY),
            ),
            VdoVideoCodec::Vp9 => Self::Vp9(
                SampleBuilder::new(SAMPLE_BUILDER_MAX_LATE, Vp9Packet::default(), 90_000)
                    .with_max_time_delay(SAMPLE_BUILDER_MAX_DELAY),
            ),
            VdoVideoCodec::Av1 => Self::Av1(
                SampleBuilder::new(SAMPLE_BUILDER_MAX_LATE, Av1Depacketizer::new(), 90_000)
                    .with_max_time_delay(SAMPLE_BUILDER_MAX_DELAY),
            ),
        }
    }

    fn push_and_pop(
        &mut self,
        now: Instant,
        pkt: rtc::rtp::Packet,
    ) -> Vec<(rtc::media::Sample, u32)> {
        let mut out = Vec::new();
        macro_rules! drain {
            ($sb:expr) => {{
                $sb.push(now, pkt);
                while let Some(item) = $sb.pop_with_timestamp(now) {
                    out.push(item);
                }
            }};
        }
        match self {
            Self::H264(sb) => drain!(sb),
            Self::Vp8(sb) => drain!(sb),
            Self::Vp9(sb) => drain!(sb),
            Self::Av1(sb) => drain!(sb),
        }
        out
    }
}

pub(crate) struct VideoTrackPumpArgs {
    pub track: Arc<dyn TrackRemote>,
    pub stream_id: String,
    pub codec: VdoVideoCodec,
    pub media_ssrc: u32,
    pub observer: Arc<ViewerObserver>,
    pub media_state: Arc<MediaStatsState>,
    pub connected: Arc<AtomicBool>,
    pub connected_notify: Arc<Notify>,
    pub pli_notify: Arc<Notify>,
}

async fn send_pli(track: &Arc<dyn TrackRemote>, media_ssrc: u32) {
    let _ = track
        .write_rtcp(vec![Box::new(PictureLossIndication {
            sender_ssrc: 0,
            media_ssrc,
        })])
        .await;
}

pub(crate) async fn pump_video_track(
    args: VideoTrackPumpArgs,
    cancel_rx: &mut watch::Receiver<bool>,
) {
    let VideoTrackPumpArgs {
        track,
        stream_id,
        codec,
        media_ssrc,
        observer,
        media_state,
        connected,
        connected_notify,
        pli_notify,
    } = args;
    let mut effective_ssrc = media_ssrc;
    let mut initial_pli_sent = false;
    let mut seen_keyframe = codec == VdoVideoCodec::Av1;
    let mut last_pli_at: Option<Instant> = None;
    if connected.load(Ordering::Acquire) {
        send_pli(&track, effective_ssrc).await;
        initial_pli_sent = true;
        last_pli_at = Some(Instant::now());
    }
    let mut builder = CodecSampleBuilder::new(codec);
    let mut last_seq: Option<u16> = None;
    let mut base_ts: Option<u32> = None;
    let mut kf_ticker = tokio::time::interval(PLI_KEYFRAME_RETRY);
    kf_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            _ = cancel_rx.changed() => {
                if *cancel_rx.borrow() {
                    break;
                }
            }
            _ = connected_notify.notified(), if !initial_pli_sent => {
                if connected.load(Ordering::Acquire) {
                    send_pli(&track, effective_ssrc).await;
                    initial_pli_sent = true;
                    last_pli_at = Some(Instant::now());
                }
            }
            _ = pli_notify.notified() => {
                let now = Instant::now();
                if connected.load(Ordering::Acquire)
                    && last_pli_at.is_none_or(|t| now.duration_since(t) >= PLI_GAP_COOLDOWN)
                {
                    last_pli_at = Some(now);
                    send_pli(&track, effective_ssrc).await;
                }
            }
            _ = kf_ticker.tick(), if !seen_keyframe && connected.load(Ordering::Acquire) => {
                let now = Instant::now();
                if last_pli_at.is_none_or(|t| now.duration_since(t) >= PLI_GAP_COOLDOWN) {
                    last_pli_at = Some(now);
                    send_pli(&track, effective_ssrc).await;
                }
            }
            evt = track.poll() => match evt {
                Some(TrackRemoteEvent::OnRtpPacket(pkt)) => {
                    if effective_ssrc == 0 && pkt.header.ssrc != 0 {
                        effective_ssrc = pkt.header.ssrc;
                    }
                    let seq = pkt.header.sequence_number;
                    if let Some(prev) = last_seq {
                        let gap = seq.wrapping_sub(prev);
                        if gap > 1 && gap < 0x8000 {
                            let now = Instant::now();
                            if last_pli_at.is_none_or(|t| now.duration_since(t) >= PLI_GAP_COOLDOWN) {
                                last_pli_at = Some(now);
                                send_pli(&track, effective_ssrc).await;
                            }
                        }
                    }
                    last_seq = Some(seq);

                    for (sample, rtp_ts) in builder.push_and_pop(Instant::now(), pkt) {
                        if sample.data.is_empty() {
                            continue;
                        }
                        let origin = *base_ts.get_or_insert(rtp_ts);
                        let pts_us = (rtp_ts.wrapping_sub(origin) as u64) * 1_000_000 / 90_000;
                        let is_keyframe = detect_keyframe(codec, &sample.data);
                        if is_keyframe {
                            seen_keyframe = true;
                        }
                        media_state.record_video_frame(0, 0);
                        if let Some(sink) = observer.video_sink.lock().unwrap_or_else(|e| e.into_inner()).clone() {
                            sink.on_video_frame(VdoInboundVideoPacket {
                                stream_id: stream_id.clone(),
                                codec,
                                access_unit: sample.data,
                                pts_us,
                                is_keyframe,
                            });
                        }
                    }
                }
                Some(TrackRemoteEvent::OnEnded | TrackRemoteEvent::OnError) | None => break,
                _ => {}
            }
        }
    }
}

pub(crate) async fn pump_audio_track(
    track: Arc<dyn TrackRemote>,
    stream_id: String,
    observer: Arc<ViewerObserver>,
    cancel_rx: &mut watch::Receiver<bool>,
) {
    let mut opus = OpusPacket;
    let mut base_ts: Option<u32> = None;
    loop {
        tokio::select! {
            _ = cancel_rx.changed() => {
                if *cancel_rx.borrow() {
                    break;
                }
            }
            evt = track.poll() => match evt {
                Some(TrackRemoteEvent::OnRtpPacket(pkt)) => {
                    if let Ok(payload) = opus.depacketize(&pkt.payload)
                        && !payload.is_empty()
                    {
                        let origin = *base_ts.get_or_insert(pkt.header.timestamp);
                        let pts_us = (pkt.header.timestamp.wrapping_sub(origin) as u64) * 1_000_000 / 48_000;
                        if let Some(sink) = observer.audio_sink.lock().unwrap_or_else(|e| e.into_inner()).clone() {
                            sink.on_audio_packet(VdoInboundAudioPacket {
                                stream_id: stream_id.clone(),
                                opus_packet: payload,
                                pts_us,
                            });
                        }
                    }
                }
                Some(TrackRemoteEvent::OnEnded | TrackRemoteEvent::OnError) | None => break,
                _ => {}
            }
        }
    }
}

fn detect_keyframe(codec: VdoVideoCodec, data: &[u8]) -> bool {
    match codec {
        VdoVideoCodec::H264 => {
            let mut i = 0;
            while i + 3 < data.len() {
                if data[i] == 0 && data[i + 1] == 0 {
                    let header_idx = if data[i + 2] == 1 {
                        i + 3
                    } else if i + 4 < data.len() && data[i + 2] == 0 && data[i + 3] == 1 {
                        i + 4
                    } else {
                        i += 1;
                        continue;
                    };
                    if header_idx < data.len() && (data[header_idx] & 0x1F) == 5 {
                        return true;
                    }
                    i = header_idx;
                    continue;
                }
                i += 1;
            }
            false
        }
        VdoVideoCodec::Vp8 => !data.is_empty() && (data[0] & 0x01) == 0,
        VdoVideoCodec::Vp9 => !data.is_empty() && (data[0] & 0x04) == 0,
        VdoVideoCodec::Av1 => false,
    }
}
