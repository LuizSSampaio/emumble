//! VDO.ninja signaling, WebRTC transport, and Mumble channel stream discovery boundary.
//!
//! Phase 1 provides the decoupled trait, DTO, validation, and secret-redacting request
//! contracts; concrete VDO.ninja signaling, WebRTC peer transport, and Murmur-safe
//! `TextMessage` discovery land in Phase 5 (`#11`).

pub mod traits;

pub use traits::{
    BoxFuture, DEFAULT_SIGNALING_URL, MAX_LABEL_LEN, MAX_ROOM_ID_LEN, MAX_STREAM_ID_LEN,
    StreamAnnouncement, StubVdoCoordinator, VdoCoordinator, VdoError, VdoIceServer,
    VdoPublishRequest, VdoRole, VdoRoomId, VdoSignalingConfig, VdoSignalingState, VdoStreamInfo,
    VdoStreamState, VdoSubscribeRequest, VdoVideoCodec, WebRtcMetrics,
};
