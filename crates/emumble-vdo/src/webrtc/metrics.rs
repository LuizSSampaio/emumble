//! Periodic WebRTC statistics sampler extracting `WebRtcMetrics` and ICE state.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use rtc::peer_connection::state::RTCIceConnectionState;
use rtc::rtp_transceiver::rtp_sender::RtpCodecKind;
use rtc::statistics::StatsSelector;
use rtc::statistics::report::{RTCStatsReport, RTCStatsReportEntry};
use rtc::statistics::stats::ice_candidate_pair::RTCStatsIceCandidatePairState;
use tokio::sync::watch;
use tokio::task::JoinHandle;
use webrtc::peer_connection::PeerConnection;

use super::config::ice_state_to_string;
use crate::traits::WebRtcMetrics;

const DEFAULT_STATS_INTERVAL: Duration = Duration::from_secs(1);

/// Shared frame counters/dimensions updated by publisher or viewer media paths.
#[derive(Debug, Default)]
pub struct MediaStatsState {
    pub frames: AtomicU64,
    pub width: AtomicU32,
    pub height: AtomicU32,
}

impl MediaStatsState {
    pub fn record_video_frame(&self, width: u32, height: u32) {
        self.frames.fetch_add(1, Ordering::Relaxed);
        if width > 0 {
            self.width.store(width, Ordering::Relaxed);
        }
        if height > 0 {
            self.height.store(height, Ordering::Relaxed);
        }
    }
}

/// Direction of the peer connection being sampled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatsDirection {
    Publish,
    Subscribe,
}

pub struct PrevSnapshot {
    at: Instant,
    bytes: u64,
    frames: u64,
}

/// Extracts [`WebRtcMetrics`] from an [`RTCStatsReport`] and incremental deltas.
pub fn extract_metrics(
    report: &RTCStatsReport,
    direction: StatsDirection,
    media_state: &MediaStatsState,
    prev: &mut Option<PrevSnapshot>,
    now: Instant,
) -> WebRtcMetrics {
    let mut rtt_ms = 0u32;
    for pair in report.candidate_pairs() {
        if (pair.nominated || pair.state == RTCStatsIceCandidatePairState::Succeeded)
            && pair.current_round_trip_time > 0.0
        {
            rtt_ms = (pair.current_round_trip_time * 1000.0).round() as u32;
            break;
        }
    }

    let mut total_bytes = 0u64;
    let mut width = media_state.width.load(Ordering::Relaxed);
    let mut height = media_state.height.load(Ordering::Relaxed);
    let mut stats_fps = 0.0f32;
    let mut packet_loss_pct = 0.0f32;

    match direction {
        StatsDirection::Publish => {
            for outbound in report.outbound_rtp_streams() {
                total_bytes = total_bytes.saturating_add(outbound.sent_rtp_stream_stats.bytes_sent);
                if outbound.sent_rtp_stream_stats.rtp_stream_stats.kind == RtpCodecKind::Video {
                    if outbound.frame_width > 0 {
                        width = outbound.frame_width;
                    }
                    if outbound.frame_height > 0 {
                        height = outbound.frame_height;
                    }
                    if outbound.frames_per_second > 0.0 {
                        stats_fps = outbound.frames_per_second as f32;
                    }
                }
            }
            for entry in report.iter() {
                if let RTCStatsReportEntry::RemoteInboundRtp(ri) = entry {
                    if rtt_ms == 0 && ri.round_trip_time > 0.0 {
                        rtt_ms = (ri.round_trip_time * 1000.0).round() as u32;
                    }
                    if ri.fraction_lost > 0.0 {
                        packet_loss_pct = (ri.fraction_lost as f32 * 100.0).clamp(0.0, 100.0);
                    }
                }
            }
        }
        StatsDirection::Subscribe => {
            let mut total_rx = 0u64;
            let mut total_lost = 0i64;
            for inbound in report.inbound_rtp_streams() {
                total_bytes = total_bytes.saturating_add(inbound.bytes_received);
                let recv = &inbound.received_rtp_stream_stats;
                total_rx = total_rx.saturating_add(recv.packets_received);
                total_lost = total_lost.saturating_add(recv.packets_lost);
                if recv.rtp_stream_stats.kind == RtpCodecKind::Video {
                    if inbound.frame_width > 0 {
                        width = inbound.frame_width;
                    }
                    if inbound.frame_height > 0 {
                        height = inbound.frame_height;
                    }
                    if inbound.frames_per_second > 0.0 {
                        stats_fps = inbound.frames_per_second as f32;
                    }
                }
            }
            if total_lost > 0 {
                let denom = total_rx as f64 + total_lost as f64;
                if denom > 0.0 {
                    packet_loss_pct = ((total_lost as f64 / denom) * 100.0) as f32;
                }
            }
        }
    }

    let cur_frames = media_state.frames.load(Ordering::Relaxed);
    let mut bitrate_kbps = 0u32;
    let mut computed_fps = stats_fps;

    if let Some(prev_snap) = prev.as_ref() {
        let elapsed = now.saturating_duration_since(prev_snap.at).as_secs_f64();
        if elapsed > 0.05 {
            let delta_bytes = total_bytes.saturating_sub(prev_snap.bytes);
            bitrate_kbps = ((delta_bytes as f64 * 8.0) / elapsed / 1000.0).round() as u32;
            if computed_fps <= 0.0 {
                let delta_frames = cur_frames.saturating_sub(prev_snap.frames);
                computed_fps = (delta_frames as f64 / elapsed) as f32;
            }
        }
    }

    *prev = Some(PrevSnapshot {
        at: now,
        bytes: total_bytes,
        frames: cur_frames,
    });

    WebRtcMetrics {
        rtt_ms,
        bitrate_kbps,
        fps: computed_fps,
        width,
        height,
        packet_loss_pct,
    }
}

/// Spawns a 1-second periodic `get_stats()` sampler that invokes `on_metrics` until cancelled.
pub fn spawn_metrics_sampler<F>(
    pc: Arc<dyn PeerConnection>,
    direction: StatsDirection,
    media_state: Arc<MediaStatsState>,
    mut ice_rx: watch::Receiver<RTCIceConnectionState>,
    mut cancel_rx: watch::Receiver<bool>,
    on_metrics: F,
) -> JoinHandle<()>
where
    F: Fn(WebRtcMetrics, String) + Send + Sync + 'static,
{
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(DEFAULT_STATS_INTERVAL);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut prev: Option<PrevSnapshot> = None;

        loop {
            tokio::select! {
                _ = cancel_rx.changed() => {
                    if *cancel_rx.borrow() {
                        break;
                    }
                }
                _ = ticker.tick() => {
                    if *cancel_rx.borrow() {
                        break;
                    }
                    let now = Instant::now();
                    let report = pc.get_stats(now, StatsSelector::None).await;
                    let metrics = extract_metrics(&report, direction, &media_state, &mut prev, now);
                    let ice_state = ice_state_to_string(*ice_rx.borrow_and_update());
                    on_metrics(metrics, ice_state);
                }
            }
        }
    })
}
