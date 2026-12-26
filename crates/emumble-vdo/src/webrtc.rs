//! WebRTC transport engine (`webrtc 0.21` + `rtc 0.21`) for VDO.ninja streams.

pub mod config;
pub mod interceptor;
pub mod metrics;
pub mod peer_common;
pub mod peer_signaling;
pub mod publisher;
pub mod publisher_peer;
pub mod publisher_tracks;
pub mod viewer;
pub mod viewer_depacketize;
pub mod viewer_media;
pub mod viewer_peer;

pub use config::{
    WebRtcPeerConfig, build_media_and_interceptors, codec_from_mime, ice_state_to_string,
    is_loopback_url, opus_codec_spec, udp_addrs_for_signaling, video_codec_spec,
};
pub use interceptor::{RTCP_FORWARDER_SLOT, RtcpForwarderBuilder, RtcpForwarderInterceptor};
pub use metrics::{MediaStatsState, StatsDirection, extract_metrics, spawn_metrics_sampler};
pub use publisher::{
    PublisherMetricsCb, PublisherObserver, PublisherPeerClosedCb, PublisherSession,
    PublisherSessionArgs,
};
pub use viewer::{
    ViewerActiveCb, ViewerClosedCb, ViewerMetricsCb, ViewerObserver, ViewerSession,
    ViewerSessionArgs,
};
