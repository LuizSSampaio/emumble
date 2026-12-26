//! Live VDO.ninja coordinator, media port traits, and coordinator event stream.

use bytes::Bytes;

use crate::traits::{VdoSignalingState, VdoStreamInfo, VdoVideoCodec, WebRtcMetrics};

pub mod coordinator;
pub mod observers;
pub mod peer_handlers;
pub mod sessions;
pub mod signal_dispatch;
pub mod state;
pub mod trait_impl;

pub use coordinator::LiveVdoCoordinator;

/// Encoded video frame pushed from the application media pipeline to [`LiveVdoCoordinator`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VdoEncodedVideoFrame {
    pub codec: VdoVideoCodec,
    pub data: Bytes,
    pub pts_us: u64,
    pub is_keyframe: bool,
    pub width: u32,
    pub height: u32,
    pub duration_us: u64,
}

/// Depacketized inbound video access unit delivered to [`VdoInboundVideoSink`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VdoInboundVideoPacket {
    pub stream_id: String,
    pub codec: VdoVideoCodec,
    pub access_unit: Bytes,
    pub pts_us: u64,
    pub is_keyframe: bool,
}

/// Inbound Opus audio packet delivered to [`VdoInboundAudioSink`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VdoInboundAudioPacket {
    pub stream_id: String,
    pub opus_packet: Bytes,
    pub pts_us: u64,
}

/// Application callback notified when a remote viewer requests a keyframe via RTCP PLI/FIR.
pub trait VdoKeyframeRequestSink: Send + Sync {
    fn on_keyframe_requested(&self, stream_id: &str);
}

/// Application callback receiving depacketized inbound video frames for a subscribed stream.
pub trait VdoInboundVideoSink: Send + Sync {
    fn on_video_frame(&self, frame: VdoInboundVideoPacket);
}

/// Application callback receiving inbound Opus audio packets for a subscribed stream.
pub trait VdoInboundAudioSink: Send + Sync {
    fn on_audio_packet(&self, packet: VdoInboundAudioPacket);
}

/// Lifecycle, telemetry, and password events emitted by [`LiveVdoCoordinator`].
#[derive(Debug, Clone, PartialEq)]
pub enum VdoCoordinatorEvent {
    SignalingStateChanged(VdoSignalingState),
    StreamUpdated(VdoStreamInfo),
    MetricsUpdated {
        stream_id: String,
        metrics: WebRtcMetrics,
        ice_state: String,
    },
    PeerClosed {
        stream_id: String,
        reason: String,
    },
    PasswordFailed {
        stream_id: String,
    },
}
