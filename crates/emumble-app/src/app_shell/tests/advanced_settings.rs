use emumble_app::state::{AppState, SettingsTab};
use emumble_core::ConnectionPhase;

use super::helpers::{click_key, element_keys, open_settings, shell_runtime};

#[test]
fn debug_advanced_settings_toggle_hidden_audio_and_summary_panels() {
    let state = AppState {
        connection_phase: ConnectionPhase::Connected,
        ..AppState::default()
    };
    let mut rt = shell_runtime(state);
    open_settings(&mut rt);
    click_key(&mut rt, "settings-tab-interface");
    rt.state.settings_panel.search.set("debug");
    rt.frame(0.0);

    let keys = element_keys(&rt);
    assert!(keys.contains("settings-advanced-section"));
    assert!(keys.contains("settings-ui-show-mumble-summary"));
    assert!(keys.contains("settings-ui-show-audio-voice"));
    let keys = element_keys(&rt);
    for panel in ["audio-panel-card", "mumble-summary-card"] {
        assert!(!keys.contains(panel), "panel {panel} should start hidden");
    }

    click_key(&mut rt, "settings-ui-show-mumble-summary-toggle");
    click_key(&mut rt, "settings-ui-show-audio-voice-toggle");
    {
        let ui = &rt.state.settings_panel.draft.ui;
        assert!(ui.show_mumble_session_summary);
        assert!(ui.show_audio_voice_panel);
    }
    let keys = element_keys(&rt);
    for panel in ["audio-panel-card", "mumble-summary-card"] {
        assert!(!keys.contains(panel), "panel {panel} waits for save");
    }

    click_key(&mut rt, "settings-save-button");
    rt.frame(0.0);
    let keys = element_keys(&rt);
    for panel in ["audio-panel-card", "mumble-summary-card"] {
        assert!(
            keys.contains(panel),
            "panel {panel} should render after save"
        );
    }

    rt.state.settings_panel.search.set("debug");
    rt.frame(0.0);
    click_key(&mut rt, "settings-ui-show-mumble-summary-toggle");
    click_key(&mut rt, "settings-ui-show-audio-voice-toggle");
    click_key(&mut rt, "settings-save-button");
    assert!(!rt.state.settings.ui.show_mumble_session_summary);
    assert!(!rt.state.settings.ui.show_audio_voice_panel);
    rt.frame(0.016);
    rt.settle_all();
    rt.frame(0.0);
    let keys = element_keys(&rt);
    for panel in ["audio-panel-card", "mumble-summary-card"] {
        assert!(
            !keys.contains(panel),
            "panel {panel} should hide after disable"
        );
    }
    assert_eq!(rt.state.settings_panel.tab, SettingsTab::Interface);
}
