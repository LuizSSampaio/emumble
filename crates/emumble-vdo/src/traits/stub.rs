//! Placeholder VDO.ninja coordinator used until Phase 5 signaling and WebRTC wiring lands.

use std::fmt;
use std::sync::Arc;

use emumble_core::error::EmumbleError;
use emumble_core::events::{NoopUiWaker, UiWaker};
use tokio::sync::watch;
use tracing::debug;

use super::config::{VdoPublishRequest, VdoSignalingConfig, VdoSubscribeRequest};
use super::service::{BoxFuture, MAX_STREAM_ID_LEN, VdoCoordinator, VdoError};
use super::types::{
    StreamAnnouncement, VdoRoomId, VdoSignalingState, VdoStreamInfo, WebRtcMetrics,
};
use super::validation::{validate_label, validate_optional_secret, validate_safe_token};

/// Placeholder VDO.ninja coordinator used until Phase 5 signaling and WebRTC wiring lands.
pub struct StubVdoCoordinator {
    signaling_tx: watch::Sender<VdoSignalingState>,
    waker: Arc<dyn UiWaker>,
}

impl StubVdoCoordinator {
    /// Creates a new stub VDO.ninja coordinator with a no-op UI waker.
    pub fn new() -> Self {
        Self::with_waker(Arc::new(NoopUiWaker))
    }

    /// Creates a new stub VDO.ninja coordinator with an injected UI waker.
    ///
    /// The stub never emits spurious wakes on rejected or unimplemented calls.
    pub fn with_waker(waker: Arc<dyn UiWaker>) -> Self {
        let (signaling_tx, _) = watch::channel(VdoSignalingState::Disconnected);
        Self {
            signaling_tx,
            waker,
        }
    }

    /// Returns a watch receiver observing signaling connection state transitions.
    pub fn subscribe_signaling_state(&self) -> watch::Receiver<VdoSignalingState> {
        self.signaling_tx.subscribe()
    }

    /// Returns the injected UI waker reference.
    pub fn waker(&self) -> &dyn UiWaker {
        self.waker.as_ref()
    }
}

impl Default for StubVdoCoordinator {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for StubVdoCoordinator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StubVdoCoordinator")
            .field("signaling_state", &*self.signaling_tx.borrow())
            .finish_non_exhaustive()
    }
}

impl VdoCoordinator for StubVdoCoordinator {
    fn start_publish(
        &self,
        stream_id: String,
        label: String,
    ) -> BoxFuture<'_, Result<StreamAnnouncement, EmumbleError>> {
        Box::pin(async move {
            validate_safe_token("stream_id", &stream_id, MAX_STREAM_ID_LEN)?;
            validate_label(&label)?;
            debug!(%stream_id, %label, "stub vdo start_publish invoked");
            Err(VdoError::Unimplemented("start_publish").into())
        })
    }

    fn stop_publish(&self, stream_id: String) -> BoxFuture<'_, Result<(), EmumbleError>> {
        Box::pin(async move {
            validate_safe_token("stream_id", &stream_id, MAX_STREAM_ID_LEN)?;
            debug!(%stream_id, "stub vdo stop_publish invoked");
            Err(VdoError::Unimplemented("stop_publish").into())
        })
    }

    fn subscribe(
        &self,
        stream_id: String,
        password: Option<String>,
    ) -> BoxFuture<'_, Result<(), EmumbleError>> {
        Box::pin(async move {
            validate_safe_token("stream_id", &stream_id, MAX_STREAM_ID_LEN)?;
            validate_optional_secret("password", password.as_deref())?;
            let has_password = password.is_some();
            debug!(%stream_id, has_password, "stub vdo subscribe invoked");
            Err(VdoError::Unimplemented("subscribe").into())
        })
    }

    fn metrics(&self, stream_id: &str) -> Option<WebRtcMetrics> {
        debug!(?stream_id, "stub vdo metrics queried");
        None
    }

    fn signaling_state(&self) -> VdoSignalingState {
        *self.signaling_tx.borrow()
    }

    fn active_streams(&self) -> Vec<VdoStreamInfo> {
        Vec::new()
    }

    fn join_room(
        &self,
        config: VdoSignalingConfig,
        room_id: VdoRoomId,
    ) -> BoxFuture<'_, Result<(), EmumbleError>> {
        Box::pin(async move {
            config.validate()?;
            let signaling_url = config
                .signaling_url
                .split_once(['?', '#'])
                .map_or(config.signaling_url.as_str(), |(base, _)| base);
            debug!(
                %signaling_url,
                ice_server_count = config.ice_servers.len(),
                %room_id,
                "stub vdo join_room invoked"
            );
            Err(VdoError::Unimplemented("join_room").into())
        })
    }

    fn leave_room(&self, room_id: VdoRoomId) -> BoxFuture<'_, Result<(), EmumbleError>> {
        Box::pin(async move {
            debug!(%room_id, "stub vdo leave_room invoked");
            Err(VdoError::Unimplemented("leave_room").into())
        })
    }

    fn start_publish_request(
        &self,
        request: VdoPublishRequest,
    ) -> BoxFuture<'_, Result<VdoStreamInfo, EmumbleError>> {
        Box::pin(async move {
            request.validate()?;
            debug!(?request, "stub vdo start_publish_request invoked");
            Err(VdoError::Unimplemented("start_publish_request").into())
        })
    }

    fn subscribe_request(
        &self,
        request: VdoSubscribeRequest,
    ) -> BoxFuture<'_, Result<(), EmumbleError>> {
        Box::pin(async move {
            request.validate()?;
            debug!(?request, "stub vdo subscribe_request invoked");
            Err(VdoError::Unimplemented("subscribe_request").into())
        })
    }

    fn unsubscribe(&self, stream_id: String) -> BoxFuture<'_, Result<(), EmumbleError>> {
        Box::pin(async move {
            validate_safe_token("stream_id", &stream_id, MAX_STREAM_ID_LEN)?;
            debug!(%stream_id, "stub vdo unsubscribe invoked");
            Err(VdoError::Unimplemented("unsubscribe").into())
        })
    }

    fn disconnect(&self) -> BoxFuture<'_, Result<(), EmumbleError>> {
        Box::pin(async {
            debug!("stub vdo disconnect invoked");
            Err(VdoError::Unimplemented("disconnect").into())
        })
    }
}
