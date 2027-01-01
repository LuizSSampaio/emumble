use emumble_app::state::AppState;
use emumble_core::{
    ConnectionPhase, VdoMetricsDto, VdoRoleDto, VdoSignalingStateDto, VdoStreamInfoDto,
    VdoStreamStateDto, VdoVideoCodecDto,
};

use super::helpers::{element_keys, shell_runtime};

fn streaming_state(show_debug: bool) -> AppState {
    let mut state = AppState {
        connection_phase: ConnectionPhase::Connected,
        vdo_signaling_state: VdoSignalingStateDto::Connected,
        ..AppState::default()
    };
    state.settings.ui.show_vdo_debug_panel = show_debug;
    state.vdo_streams.insert(
        "stream_1".to_owned(),
        VdoStreamInfoDto {
            stream_id: "stream_1".to_owned(),
            room_id: "room".to_owned(),
            label: "Desktop".to_owned(),
            peer_id: Some("peer".to_owned()),
            publisher_name: Some("bob".to_owned()),
            role: VdoRoleDto::Subscribe,
            state: VdoStreamStateDto::Active,
            channel_id: Some(4),
            has_audio: true,
            password_protected: false,
            video_codec: Some(VdoVideoCodecDto::H264),
            width: Some(1920),
            height: Some(1080),
            generation: None,
        },
    );
    state.vdo_metrics.insert(
        "stream_1".to_owned(),
        VdoMetricsDto {
            rtt_ms: 25,
            bitrate_kbps: 4_000,
            fps_centi: 6_000,
            width: 1920,
            height: 1080,
            packet_loss_bp: 125,
            ice_state: "connected".to_owned(),
        },
    );
    state
}

#[test]
fn vdo_debug_panel_is_hidden_by_default_and_shows_diagnostics_when_enabled() {
    let mut hidden = shell_runtime(streaming_state(false));
    hidden.frame(0.0);
    let keys = element_keys(&hidden);
    for key in [
        "vdo-summary-card",
        "vdo-debug-title",
        "vdo-signaling-summary",
    ] {
        assert!(!keys.contains(key), "hidden debug panel leaked key {key}");
    }

    let mut shown = shell_runtime(streaming_state(true));
    shown.frame(0.0);
    let keys = element_keys(&shown);
    for key in [
        "vdo-summary-card",
        "vdo-debug-title",
        "vdo-signaling-summary",
        "vdo-active-stream-0",
    ] {
        assert!(keys.contains(key), "shown debug panel missing key {key}");
    }
}
