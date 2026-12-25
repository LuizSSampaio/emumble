//! VDO.ninja signaling, room/stream DTOs, secret-redacting requests, and coordinator traits.

mod config;
mod service;
mod stub;
#[cfg(test)]
mod tests_stub;
#[cfg(test)]
mod tests_types;
#[cfg(test)]
mod tests_validation;
mod types;
mod validation;

pub use config::{
    DEFAULT_SIGNALING_URL, VdoIceServer, VdoPublishRequest, VdoSignalingConfig, VdoSubscribeRequest,
};
pub use service::{
    BoxFuture, MAX_LABEL_LEN, MAX_ROOM_ID_LEN, MAX_STREAM_ID_LEN, VdoCoordinator, VdoError,
};
pub use stub::StubVdoCoordinator;
pub use types::{
    StreamAnnouncement, VdoRole, VdoRoomId, VdoSignalingState, VdoStreamInfo, VdoStreamState,
    VdoVideoCodec, WebRtcMetrics,
};
