//! VDO.ninja signaling, WebRTC transport, and Mumble channel stream discovery boundary.
//!
//! Phase 1 provides the decoupled trait, DTO, validation, and secret-redacting request
//! contracts; concrete VDO.ninja signaling, WebRTC peer transport, and Murmur-safe
//! `TextMessage` discovery land in Phase 5 (`#11`).

pub mod discovery;
pub mod live;
pub mod protocol;
pub mod signal_server;
pub mod signaling;
pub mod traits;
pub mod webrtc;

pub use discovery::{
    AnnouncementInput, ChannelStreamLifecycle, DiscoveredChannelStream, DiscoveryOp,
    LifecycleAction, LocalShareConfig, ParsedVdoLink, format_announcement,
    format_stop_announcement, parse_vdo_messages, parse_vdo_messages_with_hosts, parse_vdo_url,
};
pub use live::{
    LiveVdoCoordinator, VdoCoordinatorEvent, VdoEncodedVideoFrame, VdoInboundAudioPacket,
    VdoInboundAudioSink, VdoInboundVideoPacket, VdoInboundVideoSink, VdoKeyframeRequestSink,
};
pub use traits::{
    BoxFuture, DEFAULT_SIGNALING_URL, MAX_LABEL_LEN, MAX_ROOM_ID_LEN, MAX_STREAM_ID_LEN,
    StreamAnnouncement, StubVdoCoordinator, VdoCoordinator, VdoError, VdoIceServer,
    VdoPublishRequest, VdoRole, VdoRoomId, VdoSignalingConfig, VdoSignalingState, VdoStreamInfo,
    VdoStreamState, VdoSubscribeRequest, VdoVideoCodec, WebRtcMetrics,
};
