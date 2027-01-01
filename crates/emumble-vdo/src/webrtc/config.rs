//! WebRTC peer configuration, ICE/TURN resolution guard, and media engine setup.

use std::net::IpAddr;

use rtc::interceptor::{Registry, Slot};
use rtc::peer_connection::configuration::interceptor_registry::register_default_interceptors;
use rtc::peer_connection::configuration::media_engine::{
    MIME_TYPE_AV1, MIME_TYPE_H264, MIME_TYPE_OPUS, MIME_TYPE_VP8, MIME_TYPE_VP9, MediaEngine,
};
use rtc::peer_connection::state::RTCIceConnectionState;
use rtc::peer_connection::transport::RTCIceServer;
use rtc::rtp_transceiver::rtp_sender::{
    RTCPFeedback, RTCRtpCodec, RTCRtpCodecParameters, RtpCodecKind,
};
use url::Url;

use super::interceptor::{RTCP_FORWARDER_SLOT, RtcpForwarderBuilder};
use crate::protocol::turn::{
    DEFAULT_TURN_SERVERS_URL, fallback_turn_servers, fetch_turn_servers, should_discover_turn,
};
use crate::traits::{VdoError, VdoIceServer, VdoSignalingConfig, VdoVideoCodec};

/// Resolved ICE and local UDP binding configuration for creating `PeerConnection`s.
#[derive(Debug, Clone)]
pub struct WebRtcPeerConfig {
    pub ice_servers: Vec<RTCIceServer>,
    pub udp_addrs: Vec<String>,
    pub allow_loopback: bool,
}

impl WebRtcPeerConfig {
    /// Resolves ICE servers (honoring the offline/custom TURN discovery guard) and UDP bind addrs.
    pub async fn from_signaling_config(
        config: &VdoSignalingConfig,
        turn_discovery_enabled: bool,
        tz_offset_minutes: i32,
        force_tcp: bool,
    ) -> Self {
        let mut vdo_servers = if should_discover_turn(
            &config.ice_servers,
            turn_discovery_enabled,
            &config.signaling_url,
        ) {
            fetch_turn_servers(DEFAULT_TURN_SERVERS_URL, tz_offset_minutes, force_tcp).await
        } else if !config.ice_servers.is_empty() {
            config.ice_servers.clone()
        } else if is_loopback_url(&config.signaling_url) {
            Vec::new()
        } else {
            fallback_turn_servers()
        };
        let has_stun = vdo_servers.iter().any(|s| {
            s.urls
                .iter()
                .any(|u| u.to_ascii_lowercase().starts_with("stun:"))
        });
        if !has_stun && !is_loopback_url(&config.signaling_url) && config.ice_servers.is_empty() {
            vdo_servers.extend(fallback_turn_servers());
        }

        let ice_servers = vdo_servers
            .into_iter()
            .map(vdo_ice_to_rtc)
            .collect::<Vec<_>>();
        let allow_loopback = is_loopback_url(&config.signaling_url);
        let udp_addrs = udp_addrs_for_signaling(&config.signaling_url);
        Self {
            ice_servers,
            udp_addrs,
            allow_loopback,
        }
    }
}

fn vdo_ice_to_rtc(server: VdoIceServer) -> RTCIceServer {
    RTCIceServer {
        urls: server.urls,
        username: server.username.unwrap_or_default(),
        credential: server.credential.unwrap_or_default(),
    }
}

/// Returns `true` when `url_str` targets a loopback host (`127.0.0.1`, `localhost`, `[::1]`).
pub fn is_loopback_url(url_str: &str) -> bool {
    let Ok(parsed) = Url::parse(url_str) else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let stripped = host.trim_start_matches('[').trim_end_matches(']');
    stripped.eq_ignore_ascii_case("localhost")
        || stripped.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// Picks local UDP bind addresses appropriate for loopback vs network signaling.
pub fn udp_addrs_for_signaling(signaling_url: &str) -> Vec<String> {
    if is_loopback_url(signaling_url) {
        vec!["127.0.0.1:0".to_owned()]
    } else {
        vec!["0.0.0.0:0".to_owned()]
    }
}

/// Returns the `RTCRtpCodec` definition for a [`VdoVideoCodec`].
pub fn video_codec_spec(codec: VdoVideoCodec) -> RTCRtpCodecParameters {
    let rtcp_feedback = vec![
        RTCPFeedback {
            typ: "ccm".to_owned(),
            parameter: "fir".to_owned(),
        },
        RTCPFeedback {
            typ: "nack".to_owned(),
            parameter: "".to_owned(),
        },
        RTCPFeedback {
            typ: "nack".to_owned(),
            parameter: "pli".to_owned(),
        },
    ];
    match codec {
        VdoVideoCodec::H264 => RTCRtpCodecParameters {
            rtp_codec: RTCRtpCodec {
                mime_type: MIME_TYPE_H264.to_owned(),
                clock_rate: 90_000,
                channels: 0,
                sdp_fmtp_line:
                    "level-asymmetry-allowed=1;packetization-mode=1;profile-level-id=42001f"
                        .to_owned(),
                rtcp_feedback,
            },
            payload_type: 102,
        },
        VdoVideoCodec::Vp8 => RTCRtpCodecParameters {
            rtp_codec: RTCRtpCodec {
                mime_type: MIME_TYPE_VP8.to_owned(),
                clock_rate: 90_000,
                channels: 0,
                sdp_fmtp_line: String::new(),
                rtcp_feedback,
            },
            payload_type: 96,
        },
        VdoVideoCodec::Vp9 => RTCRtpCodecParameters {
            rtp_codec: RTCRtpCodec {
                mime_type: MIME_TYPE_VP9.to_owned(),
                clock_rate: 90_000,
                channels: 0,
                sdp_fmtp_line: "profile-id=0".to_owned(),
                rtcp_feedback,
            },
            payload_type: 98,
        },
        VdoVideoCodec::Av1 => RTCRtpCodecParameters {
            rtp_codec: RTCRtpCodec {
                mime_type: MIME_TYPE_AV1.to_owned(),
                clock_rate: 90_000,
                channels: 0,
                sdp_fmtp_line: "profile-id=0".to_owned(),
                rtcp_feedback,
            },
            payload_type: 41,
        },
    }
}

/// Returns the `RTCRtpCodecParameters` definition for 48 kHz stereo Opus.
pub fn opus_codec_spec() -> RTCRtpCodecParameters {
    RTCRtpCodecParameters {
        rtp_codec: RTCRtpCodec {
            mime_type: MIME_TYPE_OPUS.to_owned(),
            clock_rate: 48_000,
            channels: 2,
            sdp_fmtp_line: "minptime=10;useinbandfec=1".to_owned(),
            rtcp_feedback: Vec::new(),
        },
        payload_type: 111,
    }
}

/// Builds a `MediaEngine` + `Registry` with `RtcpForwarderInterceptor` registered last.
pub fn build_media_and_interceptors(
    publish_video_codec: Option<VdoVideoCodec>,
    include_audio: bool,
) -> Result<(MediaEngine, Registry), VdoError> {
    let mut media_engine = MediaEngine::default();
    if let Some(video_codec) = publish_video_codec {
        media_engine
            .register_codec(video_codec_spec(video_codec), RtpCodecKind::Video)
            .map_err(|e| VdoError::Validation(format!("register video codec failed: {e}")))?;
        if include_audio {
            media_engine
                .register_codec(opus_codec_spec(), RtpCodecKind::Audio)
                .map_err(|e| VdoError::Validation(format!("register opus codec failed: {e}")))?;
        }
    } else {
        media_engine
            .register_default_codecs()
            .map_err(|e| VdoError::Validation(format!("register default codecs failed: {e}")))?;
    }

    let registry = register_default_interceptors(Registry::new(), &mut media_engine)
        .map_err(|e| VdoError::Validation(format!("register interceptors failed: {e}")))?
        .with(
            Slot::from(RTCP_FORWARDER_SLOT),
            RtcpForwarderBuilder::new().build(),
        );
    Ok((media_engine, registry))
}

/// Maps MIME type string (e.g. `"video/H264"`) to [`VdoVideoCodec`].
pub fn codec_from_mime(mime_type: &str) -> Option<VdoVideoCodec> {
    let lower = mime_type.to_ascii_lowercase();
    if lower == MIME_TYPE_H264.to_ascii_lowercase() {
        Some(VdoVideoCodec::H264)
    } else if lower == MIME_TYPE_VP8.to_ascii_lowercase() {
        Some(VdoVideoCodec::Vp8)
    } else if lower == MIME_TYPE_VP9.to_ascii_lowercase() {
        Some(VdoVideoCodec::Vp9)
    } else if lower == MIME_TYPE_AV1.to_ascii_lowercase() {
        Some(VdoVideoCodec::Av1)
    } else {
        None
    }
}

/// Encodes [`RTCIceConnectionState`] into a compact lowercase status string.
pub fn ice_state_to_string(state: RTCIceConnectionState) -> String {
    match state {
        RTCIceConnectionState::New => "new",
        RTCIceConnectionState::Checking => "checking",
        RTCIceConnectionState::Connected => "connected",
        RTCIceConnectionState::Completed => "completed",
        RTCIceConnectionState::Disconnected => "disconnected",
        RTCIceConnectionState::Failed => "failed",
        RTCIceConnectionState::Closed => "closed",
        _ => "unknown",
    }
    .to_owned()
}
