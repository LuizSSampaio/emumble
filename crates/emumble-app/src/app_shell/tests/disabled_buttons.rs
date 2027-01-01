//! Regression tests for disabled/grayed controls that would otherwise no-op.

use emumble_app::state::{AppState, ImageViewerAction, UiAction};
use emumble_core::{AppEvent, CaptureSourceDto, CaptureSourceKindDto, ServerBookmark};
use rune::{Color, ElementInfo, Runtime};

use super::chat_support::{TINY_PNG, snapshot};
use super::helpers::{click_key, click_settings_key, open_settings, shell_runtime};

fn element(rt: &Runtime<AppState>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"))
}

fn is_gray(color: Color) -> bool {
    (color.r - color.g).abs() < 1e-3 && (color.g - color.b).abs() < 1e-3
}

fn assert_disabled_button(rt: &Runtime<AppState>, key: &str) {
    let el = element(rt, key);
    assert!(el.disabled, "{key} should be disabled");
    assert!(
        is_gray(el.fill),
        "{key} fill should be grayscale: {:?}",
        el.fill
    );
}

#[test]
fn chat_send_is_disabled_until_the_message_is_sendable() {
    let mut state = AppState::default();
    state.apply_event(AppEvent::ServerSynced(snapshot(1, 4, Some(5), None)));
    let mut rt = shell_runtime(state);
    rt.frame(0.0);

    assert_disabled_button(&rt, "chat-send-button");
    rt.click("chat-send-button");
    rt.frame(0.0);
    assert!(rt.state.take_pending_commands().is_empty());

    rt.update(|s, _| {
        s.dispatch(UiAction::SetComposer("hello!".to_owned()));
    });
    rt.frame(0.0);
    assert_disabled_button(&rt, "chat-send-button");

    rt.update(|s, _| {
        s.dispatch(UiAction::SetComposer("hi".to_owned()));
    });
    rt.frame(0.0);
    assert!(!element(&rt, "chat-send-button").disabled);
    rt.click("chat-send-button");
    rt.frame(0.0);
    assert!(rt.state.take_pending_commands().iter().any(|cmd| matches!(
        cmd,
        emumble_core::BackendCommand::SendTextMessage { html, .. } if html == "hi"
    )));
}

#[test]
fn image_viewer_zoom_and_reset_buttons_disable_at_their_limits() {
    let mut state = AppState::default();
    state.apply_event(AppEvent::ServerSynced(snapshot(
        1,
        4,
        Some(5_000),
        Some(8_192),
    )));
    let uri = emumble_mumble::encode_image_data_uri("image/png", TINY_PNG).expect("data uri");
    state.apply_event(AppEvent::TextMessageReceived(
        emumble_core::SanitizedTextMessage {
            actor_session: Some(2),
            target: emumble_core::ChatTarget {
                channels: vec![4],
                ..Default::default()
            },
            html: format!("<img src=\"{uri}\"/>"),
            spans: Vec::new(),
        },
    ));
    let mut rt = shell_runtime(state);
    rt.frame(0.0);
    click_key(&mut rt, "chat-image-0-0");
    rt.settle_all();
    rt.frame(0.0);

    assert_disabled_button(&rt, "image-viewer-reset");
    assert_disabled_button(&rt, "image-viewer-zoom-level");
    assert!(!element(&rt, "image-viewer-zoom-in").disabled);
    assert!(!element(&rt, "image-viewer-zoom-out").disabled);

    click_key(&mut rt, "image-viewer-rotate-right");
    assert!(!element(&rt, "image-viewer-reset").disabled);
    click_key(&mut rt, "image-viewer-reset");
    assert_disabled_button(&rt, "image-viewer-reset");

    rt.update(|s, _| {
        s.dispatch(UiAction::ImageViewer(ImageViewerAction::ZoomByFactor(0.01)));
    });
    rt.frame(0.0);
    assert_disabled_button(&rt, "image-viewer-zoom-out");
    assert!(!element(&rt, "image-viewer-zoom-in").disabled);

    rt.update(|s, _| {
        s.dispatch(UiAction::ImageViewer(ImageViewerAction::ZoomByFactor(
            100.0,
        )));
    });
    rt.frame(0.0);
    assert_disabled_button(&rt, "image-viewer-zoom-in");
    assert!(!element(&rt, "image-viewer-zoom-out").disabled);
}

#[test]
fn settings_bounds_reset_shortcuts_and_updates_disable_when_inactive() {
    let mut rt = shell_runtime(AppState::default());
    open_settings(&mut rt);

    assert_disabled_button(&rt, "settings-reset-button");
    click_settings_key(&mut rt, "settings-toggle-aec");
    assert!(!element(&rt, "settings-reset-button").disabled);
    click_settings_key(&mut rt, "settings-reset-button");
    assert_disabled_button(&rt, "settings-reset-button");

    rt.update(|s, _| {
        let mut draft = s.settings_panel.draft.clone();
        draft.audio.master_output_gain_millis = 0;
        s.dispatch(UiAction::UpdateSettingsDraft(Box::new(draft)));
    });
    rt.frame(0.0);
    assert_disabled_button(&rt, "settings-volume-down");
    assert!(!element(&rt, "settings-volume-up").disabled);

    rt.update(|s, _| {
        let mut draft = s.settings_panel.draft.clone();
        draft.audio.master_output_gain_millis = 2_000;
        s.dispatch(UiAction::UpdateSettingsDraft(Box::new(draft)));
    });
    rt.frame(0.0);
    assert_disabled_button(&rt, "settings-volume-up");
    assert!(!element(&rt, "settings-volume-down").disabled);

    click_key(&mut rt, "settings-tab-keybinds");
    assert_disabled_button(&rt, "settings-ui-mute-shortcut-clear");
    assert!(!element(&rt, "settings-ui-mute-shortcut-bind").disabled);
    click_settings_key(&mut rt, "settings-ui-mute-shortcut-bind");
    assert_disabled_button(&rt, "settings-ui-mute-shortcut-bind");
    assert!(!element(&rt, "settings-ui-mute-shortcut-clear").disabled);

    click_key(&mut rt, "settings-tab-updates");
    click_settings_key(&mut rt, "settings-updates-check-button");
    assert_eq!(
        rt.state.update_status.phase,
        emumble_core::UpdatePhaseDto::Checking
    );
    assert_disabled_button(&rt, "settings-updates-check-button");
}

#[test]
fn bookmark_order_ping_layout_and_share_actions_disable_when_noops() {
    let mut state = AppState::default();
    let mut rt = shell_runtime(state.clone());
    rt.frame(0.0);
    click_key(&mut rt, "connect-bookmarks-button");
    assert_disabled_button(&rt, "bookmarks-ping-all");
    click_key(&mut rt, "bookmarks-modal-close");

    let first = ServerBookmark::new("A", "a.test", "alice").unwrap();
    let second = ServerBookmark::new("B", "b.test", "bob").unwrap();
    state.bookmarks = vec![first.clone(), second.clone()];
    rt = shell_runtime(state);
    rt.frame(0.0);
    click_key(&mut rt, "connect-bookmarks-button");
    assert_disabled_button(&rt, &format!("bookmark-up-{}", first.id));
    assert!(!element(&rt, &format!("bookmark-down-{}", first.id)).disabled);
    assert!(!element(&rt, &format!("bookmark-up-{}", second.id)).disabled);
    assert_disabled_button(&rt, &format!("bookmark-down-{}", second.id));
    assert!(!element(&rt, "bookmarks-ping-all").disabled);
    click_key(&mut rt, "bookmarks-modal-close");

    open_settings(&mut rt);
    click_key(&mut rt, "settings-tab-layout");
    assert_disabled_button(&rt, "settings-layout-reset");
    click_settings_key(&mut rt, "settings-layout-move-later-video-stage");
    assert!(!element(&rt, "settings-layout-reset").disabled);
    assert!(!element(&rt, "settings-layout-move-earlier-video-stage").disabled);

    let mut share = AppState::default();
    share.apply_event(AppEvent::ServerSynced(snapshot(1, 4, None, None)));
    let mut rt = shell_runtime(share);
    rt.frame(0.0);
    click_key(&mut rt, "share-screen-button");
    assert_disabled_button(&rt, "share-start-button");
    assert_disabled_button(&rt, "share-picker-refresh");
    rt.update(|s, _| {
        s.apply_event(AppEvent::CaptureSourcesUpdated {
            sources: vec![CaptureSourceDto {
                id: "mon-0".to_owned(),
                title: "Monitor 1".to_owned(),
                kind: CaptureSourceKindDto::Monitor,
                width: 1920,
                height: 1080,
                thumbnail: None,
            }],
            has_native_display_selector: false,
        });
    });
    rt.frame(0.0);
    assert!(!element(&rt, "share-start-button").disabled);
    assert!(!element(&rt, "share-picker-refresh").disabled);
    assert_disabled_button(&rt, "capture-source-select-mon-0");
}
