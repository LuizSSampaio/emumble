//! VDO.ninja error types, identifier length limits, and [`VdoCoordinator`] trait.

use std::future::Future;
use std::pin::Pin;

use emumble_core::error::EmumbleError;
use thiserror::Error;

use super::config::{VdoPublishRequest, VdoSignalingConfig, VdoSubscribeRequest};
use super::types::{
    StreamAnnouncement, VdoRoomId, VdoSignalingState, VdoStreamInfo, WebRtcMetrics,
};

/// Dyn-compatible pinned future alias for asynchronous VDO.ninja operations.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Maximum allowed length in bytes for a [`VdoRoomId`].
pub const MAX_ROOM_ID_LEN: usize = 64;
/// Maximum allowed length in bytes for a VDO.ninja stream identifier.
pub const MAX_STREAM_ID_LEN: usize = 64;
/// Maximum allowed length in bytes for a human-readable stream label.
pub const MAX_LABEL_LEN: usize = 256;

/// Errors produced by the VDO.ninja domain crate.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum VdoError {
    #[error("vdo coordinator operation is not yet implemented: {0}")]
    Unimplemented(&'static str),

    #[error("vdo validation failed: {0}")]
    Validation(String),

    #[error("invalid vdo signaling state for {operation}: current state is {state:?}")]
    InvalidState {
        operation: &'static str,
        state: VdoSignalingState,
    },

    #[error("vdo stream not found: {0}")]
    StreamNotFound(String),
}

impl From<VdoError> for EmumbleError {
    fn from(err: VdoError) -> Self {
        Self::Vdo(err.to_string())
    }
}

/// Dyn-compatible asynchronous boundary for VDO.ninja signaling and WebRTC streams.
pub trait VdoCoordinator: Send + Sync {
    /// Starts publishing a local stream and produces its channel announcement metadata.
    fn start_publish(
        &self,
        stream_id: String,
        label: String,
    ) -> BoxFuture<'_, Result<StreamAnnouncement, EmumbleError>>;

    /// Stops publishing the specified local stream.
    fn stop_publish(&self, stream_id: String) -> BoxFuture<'_, Result<(), EmumbleError>>;

    /// Subscribes to a remote stream with an optional password.
    fn subscribe(
        &self,
        stream_id: String,
        password: Option<String>,
    ) -> BoxFuture<'_, Result<(), EmumbleError>>;

    /// Returns the latest transport metrics for a stream, if active.
    fn metrics(&self, stream_id: &str) -> Option<WebRtcMetrics>;

    /// Returns the current signaling connection state.
    fn signaling_state(&self) -> VdoSignalingState {
        VdoSignalingState::Disconnected
    }

    /// Returns metadata for all currently known active streams.
    fn active_streams(&self) -> Vec<VdoStreamInfo> {
        Vec::new()
    }

    /// Connects to signaling and joins a VDO.ninja room.
    fn join_room(
        &self,
        config: VdoSignalingConfig,
        room_id: VdoRoomId,
    ) -> BoxFuture<'_, Result<(), EmumbleError>> {
        let _ = (config, room_id);
        Box::pin(async { Err(VdoError::Unimplemented("join_room").into()) })
    }

    /// Leaves the specified VDO.ninja room.
    fn leave_room(&self, room_id: VdoRoomId) -> BoxFuture<'_, Result<(), EmumbleError>> {
        let _ = room_id;
        Box::pin(async { Err(VdoError::Unimplemented("leave_room").into()) })
    }

    /// Starts publishing a local stream using structured room and codec metadata.
    fn start_publish_request(
        &self,
        request: VdoPublishRequest,
    ) -> BoxFuture<'_, Result<VdoStreamInfo, EmumbleError>> {
        let _ = request;
        Box::pin(async { Err(VdoError::Unimplemented("start_publish_request").into()) })
    }

    /// Subscribes to a remote stream using structured room metadata.
    fn subscribe_request(
        &self,
        request: VdoSubscribeRequest,
    ) -> BoxFuture<'_, Result<(), EmumbleError>> {
        let _ = request;
        Box::pin(async { Err(VdoError::Unimplemented("subscribe_request").into()) })
    }

    /// Stops subscribing to the specified remote stream.
    fn unsubscribe(&self, stream_id: String) -> BoxFuture<'_, Result<(), EmumbleError>> {
        let _ = stream_id;
        Box::pin(async { Err(VdoError::Unimplemented("unsubscribe").into()) })
    }

    /// Disconnects from signaling and tears down active peer sessions.
    fn disconnect(&self) -> BoxFuture<'_, Result<(), EmumbleError>> {
        Box::pin(async { Err(VdoError::Unimplemented("disconnect").into()) })
    }
}
