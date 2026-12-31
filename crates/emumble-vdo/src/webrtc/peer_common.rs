//! Shared `PeerConnection` builder and event handler adapter.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use rtc::ice::mdns::MulticastDnsMode;
use rtc::peer_connection::configuration::setting_engine::SettingEngineBuilder;
use rtc::peer_connection::state::{RTCIceConnectionState, RTCPeerConnectionState};
use rtc::peer_connection::transport::RTCIceServer;
use tokio::task::JoinHandle;
use webrtc::data_channel::DataChannel;
use webrtc::media_stream::track_remote::TrackRemote;
use webrtc::peer_connection::{
    PeerConnection, PeerConnectionBuilder, PeerConnectionEventHandler, RTCConfigurationBuilder,
    RTCPeerConnectionIceEvent,
};

use super::config::{WebRtcPeerConfig, build_media_and_interceptors};
pub use super::peer_signaling::{
    RemoteIceBuffer, generate_session_id, send_dc_bye_and_close, send_ice_candidate,
    send_local_ice_candidate, send_publisher_ice_candidate, send_sdp_description,
    send_viewer_ice_candidate, spawn_data_channel_loop, wait_ready_or_cancel,
};
use crate::protocol::wire::WireIceCandidate;
use crate::traits::{VdoError, VdoVideoCodec};

/// Returns `true` for terminal ICE failures that should tear down the peer.
pub fn is_terminal_ice_state(state: RTCIceConnectionState) -> bool {
    matches!(
        state,
        RTCIceConnectionState::Failed | RTCIceConnectionState::Closed
    )
}

/// Returns `true` for terminal peer-connection failures that should tear down the peer.
pub fn is_terminal_peer_state(state: RTCPeerConnectionState) -> bool {
    matches!(
        state,
        RTCPeerConnectionState::Failed | RTCPeerConnectionState::Closed
    )
}

/// Sends a best-effort data-channel goodbye then closes the peer and aborts tracked tasks.
pub(crate) async fn close_peer(
    pc: &Arc<dyn PeerConnection>,
    dc_slot: &Mutex<Option<Arc<dyn DataChannel>>>,
    tasks: &Mutex<Vec<JoinHandle<()>>>,
) {
    let dc = dc_slot.lock().unwrap_or_else(|e| e.into_inner()).take();
    send_dc_bye_and_close(dc, Arc::clone(pc)).await;
    for handle in tasks.lock().unwrap_or_else(|e| e.into_inner()).drain(..) {
        handle.abort();
    }
}

/// Callback target for WebRTC peer lifecycle and media events.
pub trait PeerCallbacks: Send + Sync + 'static {
    fn on_ice_candidate(&self, candidate: WireIceCandidate);
    fn on_ice_state(&self, state: RTCIceConnectionState);
    fn on_connection_state(&self, state: RTCPeerConnectionState);
    fn on_data_channel(&self, dc: Arc<dyn DataChannel>);
    fn on_track(&self, track: Arc<dyn TrackRemote>);
}

#[derive(Clone)]
pub(crate) struct ForwardPeerHandler {
    callbacks: Arc<dyn PeerCallbacks>,
}

impl ForwardPeerHandler {
    pub fn new(callbacks: Arc<dyn PeerCallbacks>) -> Self {
        Self { callbacks }
    }
}

type HandlerFut<'a> = Pin<Box<dyn Future<Output = ()> + Send + 'a>>;

impl PeerConnectionEventHandler for ForwardPeerHandler {
    fn on_ice_candidate<'life0, 'async_trait>(
        &'life0 self,
        event: RTCPeerConnectionIceEvent,
    ) -> HandlerFut<'async_trait>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            if let Ok(init) = event.candidate.to_json() {
                self.callbacks.on_ice_candidate(WireIceCandidate {
                    candidate: init.candidate,
                    sdp_mid: init.sdp_mid,
                    sdp_m_line_index: init.sdp_mline_index,
                    username_fragment: init.username_fragment,
                });
            }
        })
    }

    fn on_ice_connection_state_change<'life0, 'async_trait>(
        &'life0 self,
        state: RTCIceConnectionState,
    ) -> HandlerFut<'async_trait>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            self.callbacks.on_ice_state(state);
        })
    }

    fn on_connection_state_change<'life0, 'async_trait>(
        &'life0 self,
        state: RTCPeerConnectionState,
    ) -> HandlerFut<'async_trait>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            self.callbacks.on_connection_state(state);
        })
    }

    fn on_data_channel<'life0, 'async_trait>(
        &'life0 self,
        dc: Arc<dyn DataChannel>,
    ) -> HandlerFut<'async_trait>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            self.callbacks.on_data_channel(dc);
        })
    }

    fn on_track<'life0, 'async_trait>(
        &'life0 self,
        track: Arc<dyn TrackRemote>,
    ) -> HandlerFut<'async_trait>
    where
        'life0: 'async_trait,
        Self: 'async_trait,
    {
        Box::pin(async move {
            self.callbacks.on_track(track);
        })
    }
}

/// Builds a configured `Arc<dyn PeerConnection>`.
pub async fn create_peer_connection(
    peer_cfg: &WebRtcPeerConfig,
    publish_video_codec: Option<VdoVideoCodec>,
    include_audio: bool,
    callbacks: Arc<dyn PeerCallbacks>,
) -> Result<Arc<dyn PeerConnection>, VdoError> {
    let (media_engine, registry) =
        build_media_and_interceptors(publish_video_codec, include_audio)?;
    let config = RTCConfigurationBuilder::new()
        .with_ice_servers(peer_cfg.ice_servers.clone() as Vec<RTCIceServer>)
        .build();
    let handler = Arc::new(ForwardPeerHandler::new(callbacks));
    let mut builder = PeerConnectionBuilder::new()
        .with_configuration(config)
        .with_media_engine(media_engine)
        .with_interceptor_registry(registry)
        .with_handler(handler)
        .with_udp_addrs(peer_cfg.udp_addrs.clone());
    if peer_cfg.allow_loopback {
        let setting_engine = SettingEngineBuilder::new()
            .with_include_loopback_candidate(true)
            .with_multicast_dns_mode(MulticastDnsMode::Disabled)
            .build();
        builder = builder.with_setting_engine(setting_engine);
    }
    let pc = builder
        .build()
        .await
        .map_err(|e| VdoError::Validation(format!("PeerConnection build failed: {e}")))?;
    Ok(Arc::new(pc))
}
