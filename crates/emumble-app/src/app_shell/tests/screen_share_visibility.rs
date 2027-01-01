use emumble_app::state::{AppState, UiAction};
use emumble_core::config::VdoPreset;
use emumble_core::{
    AppEvent, BackendCommand, CaptureSourceDto, CaptureSourceKindDto, VdoChannelStreamDto,
    VdoMetricsDto,
};

use super::helpers::{click_key, element_keys, open_settings, shell_runtime};
use super::screen_share_preview::connected_snapshot;

#[test]
fn share_picker_opens_for_quality_on_native_and_non_native_selectors() {
    let mut state = AppState::default();
    state.apply_event(AppEvent::ServerSynced(connected_snapshot()));
    state.share_picker.has_native_display_selector = false;
    let mut rt = shell_runtime(state);
    rt.frame(0.0);

    click_key(&mut rt, "share-screen-button");
    assert!(rt.state.share_picker.open);
    let keys = element_keys(&rt);
    assert!(keys.contains("share-picker-sources"));
    assert!(keys.contains("share-picker-refresh"));
    assert!(keys.contains("share-picker-presets"));

    // Native selector (Wayland) still opens the modal so users can choose quality before starting,
    // while hiding the synthetic display list and refresh button.
    let mut wayland = AppState::default();
    wayland.apply_event(AppEvent::CaptureSourcesUpdated {
        sources: vec![CaptureSourceDto {
            id: "wayland-portal".to_owned(),
            title: "Wayland Portal".to_owned(),
            kind: CaptureSourceKindDto::Monitor,
            width: 1920,
            height: 1080,
            thumbnail: None,
        }],
        has_native_display_selector: true,
    });
    wayland.apply_event(AppEvent::ServerSynced(connected_snapshot()));
    let mut rt = shell_runtime(wayland);
    rt.frame(0.0);
    let _ = rt.state.take_pending_commands();

    click_key(&mut rt, "share-screen-button");
    assert!(rt.state.share_picker.open);
    assert!(
        !rt.state
            .take_pending_commands()
            .iter()
            .any(|cmd| matches!(cmd, BackendCommand::StartScreenShare(_)))
    );
    let keys = element_keys(&rt);
    assert!(keys.contains("share-picker-native-selector-note"));
    assert!(keys.contains("share-picker-presets"));
    assert!(!keys.contains("share-picker-sources"));
    assert!(!keys.contains("share-picker-refresh"));

    click_key(&mut rt, "share-preset-1080p60");
    assert_eq!(rt.state.share_picker.preset, VdoPreset::P1080_60);
    click_key(&mut rt, "share-start-button");
    assert!(!rt.state.share_picker.open);
    assert!(rt.state.take_pending_commands().iter().any(|cmd| matches!(
        cmd,
        BackendCommand::StartScreenShare(dto)
            if dto.source_id == "wayland-portal"
                && dto.preset == VdoPreset::P1080_60
                && dto.no_password
    )));
}

#[test]
fn advanced_screen_share_elements_are_hidden_for_normal_users() {
    let mut state = AppState::default();
    state.apply_event(AppEvent::ServerSynced(connected_snapshot()));
    state.apply_event(AppEvent::VdoDiscoveredStreamsUpdated {
        channel_id: 4,
        streams: vec![VdoChannelStreamDto {
            stream_id: "bob_live".to_owned(),
            channel_id: 4,
            publisher_session: Some(2),
            publisher_name: Some("bob".to_owned()),
            label: "Desktop".to_owned(),
            quality_summary: "720p30".to_owned(),
            has_audio: true,
            password_protected: false,
            unlocked: true,
            subscribed: true,
            local_owned: false,
            invite_url: "https://vdo.ninja/?view=bob_live".to_owned(),
            audio_gain_millis: 1_000,
            audio_muted: false,
        }],
    });
    state.vdo_metrics.insert(
        "bob_live".to_owned(),
        VdoMetricsDto {
            rtt_ms: 12,
            bitrate_kbps: 2_500,
            fps_centi: 3_000,
            width: 1280,
            height: 720,
            packet_loss_bp: 0,
            ice_state: "connected".to_owned(),
        },
    );
    state.chat.watched_streams.insert("bob_live".to_owned());
    let mut rt = shell_runtime(state);
    rt.frame(0.0);
    let keys = element_keys(&rt);
    assert!(!keys.contains("stage-layout-label"));
    assert!(!keys.contains("stream-stats-toggle-bob_live"));
    assert!(!keys.contains("stream-card-stats-bob_live"));
    assert!(!keys.contains("stream-card-copy-bob_live"));
    assert!(
        rt.elements()
            .iter()
            .any(|el| el.text.as_deref() == Some("Screen Share"))
    );

    open_settings(&mut rt);
    click_key(&mut rt, "settings-tab-screen-share");
    let keys = element_keys(&rt);
    assert!(!keys.contains("settings-vdo-encoder-section"));
    assert!(!keys.contains("settings-vdo-network-section"));
    assert!(!keys.contains("settings-vdo-custom-bitrate"));

    // Enabling advanced mode reveals all technical controls.
    rt.update(|s, _| {
        s.dispatch(UiAction::CloseSettings);
        s.settings.ui.show_advanced_screen_share = true;
        s.settings_panel.draft.ui.show_advanced_screen_share = true;
    });
    rt.frame(0.0);
    let keys = element_keys(&rt);
    assert!(keys.contains("stage-layout-label"));
    assert!(keys.contains("stream-stats-toggle-bob_live"));
    assert!(keys.contains("stream-card-stats-bob_live"));
    assert!(keys.contains("stream-card-copy-bob_live"));
    assert!(
        rt.elements()
            .iter()
            .any(|el| el.text.as_deref() == Some("VDO.ninja Screen Share"))
    );
}
