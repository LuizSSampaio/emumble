//! Layout page controls in the Settings modal.

use emumble_app::state::{
    AppState, LAYOUT_WORKSPACE_ID, LayoutOrientation, SettingsTab, SplitKind,
};
use rune::Runtime;

use super::super::helpers::{
    click_key, click_settings_key, element_keys, open_settings, scroll_settings, shell_runtime,
};

fn render_frame(rt: &mut Runtime<AppState>) {
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
}

#[test]
fn layout_settings_page_exposes_and_applies_every_control() {
    let mut rt = shell_runtime(AppState::default());
    open_settings(&mut rt);
    click_key(&mut rt, "settings-tab-layout");
    assert_eq!(rt.state.settings_panel.tab, SettingsTab::Layout);
    render_frame(&mut rt);
    let keys = element_keys(&rt);
    for key in [
        "settings-layout-structure-section",
        "settings-layout-orientation-workspace-horizontal",
        "settings-layout-kind-workspace-tabs",
        "settings-layout-panels-section",
        "settings-layout-move-later-video-stage",
        "settings-layout-swap-video-stage",
        "settings-layout-to-workspace-channel-tree-sidebar",
        "settings-layout-dock-chat-panel-right",
        "settings-layout-remove-chat-panel",
        "settings-layout-add-section",
        "settings-layout-add-audio-panel-card",
        "settings-layout-reset",
    ] {
        assert!(keys.contains(key), "missing layout control {key}");
    }

    click_settings_key(&mut rt, "settings-layout-orientation-workspace-horizontal");
    assert_eq!(
        rt.state
            .layout
            .split(LAYOUT_WORKSPACE_ID)
            .unwrap()
            .orientation,
        LayoutOrientation::Horizontal
    );
    click_settings_key(&mut rt, "settings-layout-kind-workspace-tabs");
    assert_eq!(
        rt.state.layout.split(LAYOUT_WORKSPACE_ID).unwrap().kind,
        SplitKind::Tabs
    );
    click_settings_key(&mut rt, "settings-layout-move-later-video-stage");
    assert_eq!(
        rt.state
            .layout
            .split(LAYOUT_WORKSPACE_ID)
            .unwrap()
            .panel_ids(),
        vec!["chat-panel", "video-stage"]
    );
    click_settings_key(&mut rt, "settings-layout-swap-chat-panel");
    assert_eq!(
        rt.state
            .layout
            .split(LAYOUT_WORKSPACE_ID)
            .unwrap()
            .panel_ids(),
        vec!["video-stage", "chat-panel"]
    );
    scroll_settings(&mut rt, -240.0);
    click_key(&mut rt, "settings-layout-dock-chat-panel-right");
    assert_eq!(
        rt.state.layout.root().children.last().map(|c| c.id()),
        Some("chat-panel")
    );
    click_settings_key(&mut rt, "settings-layout-remove-video-stage");
    assert!(!rt.state.layout.contains_panel("video-stage"));
    click_settings_key(&mut rt, "settings-layout-add-audio-panel-card");
    assert!(rt.state.layout.contains_panel("audio-panel-card"));
    click_settings_key(&mut rt, "settings-layout-reset");
    assert_eq!(
        rt.state.layout.root().children[0].id(),
        "channel-tree-sidebar"
    );
    assert!(!rt.state.layout.contains_panel("audio-panel-card"));
    click_settings_key(&mut rt, "settings-layout-to-workspace-channel-tree-sidebar");
    assert!(
        rt.state
            .layout
            .split(LAYOUT_WORKSPACE_ID)
            .unwrap()
            .contains_panel("channel-tree-sidebar")
    );
    click_settings_key(&mut rt, "settings-layout-reset");
    assert_eq!(
        rt.state.layout.root().children[0].id(),
        "channel-tree-sidebar"
    );
}
