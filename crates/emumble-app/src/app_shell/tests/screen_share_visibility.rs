use emumble_app::state::{AppState, UiAction};
use emumble_core::{
    AppEvent, BackendCommand, CaptureSourceDto, CaptureSourceKindDto, VdoChannelStreamDto,
    VdoMetricsDto,
};

use super::helpers::{click_key, element_keys, open_settings, shell_runtime};
use super::screen_share_preview::connected_snapshot;

#[test]
fn display_selector_opens_only_when_no_native_selector_or_advanced() {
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

    // Native selector skips modal in normal mode and hides fake source list if opened.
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
    let mut rt = shell_runtime(wayland);
    rt.frame(0.0);
    click_key(&mut rt, "share-screen-button");
    assert!(!rt.state.share_picker.open);
    assert!(!rt.state.notifications.is_empty());

    rt.state
        .apply_event(AppEvent::ServerSynced(connected_snapshot()));
    let _ = rt.state.take_pending_commands();
    click_key(&mut rt, "share-screen-button");
    assert!(!rt.state.share_picker.open);
    assert!(rt.state.take_pending_commands().iter().any(|cmd| matches!(
        cmd,
        BackendCommand::StartScreenShare(dto) if dto.source_id == "wayland-portal" && dto.no_password
    )));

    rt.update(|s, _| {
        s.dispatch(UiAction::OpenSharePicker);
    });
    rt.frame(0.0);
    let keys = element_keys(&rt);
    assert!(keys.contains("share-picker-native-selector-note"));
    assert!(!keys.contains("share-picker-sources"));
    assert!(!keys.contains("share-picker-refresh"));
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
