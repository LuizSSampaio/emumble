use emumble_app::state::{AppState, UiAction};
use emumble_core::BackendCommand;
use rune::{Key, KeyEvent, Mods};

use super::helpers::shell_runtime;

#[test]
fn ptt_capture_and_ui_shortcuts_are_handled_from_key_capture() {
    let mut state = AppState::default();
    state.settings.ui.mute_shortcut = Some("Ctrl+M".to_owned());
    state.settings.ui.deafen_shortcut = Some("Ctrl+D".to_owned());
    let mut rt = shell_runtime(state);
    rt.hooks.on_key_capture = Some(crate::app_shell::on_key_capture_shell);
    rt.frame(0.0);

    rt.key(KeyEvent {
        key: Key::Text("m".to_owned()),
        mods: Mods::CTRL,
    });
    rt.frame(0.0);
    assert!(rt.state.self_muted);
    let commands = rt.state.take_pending_commands();
    assert!(
        commands
            .iter()
            .any(|cmd| matches!(cmd, BackendCommand::SetSelfMute(true)))
    );
    rt.key(KeyEvent {
        key: Key::Text("d".to_owned()),
        mods: Mods::CTRL,
    });
    rt.frame(0.0);
    assert!(rt.state.self_deafened);

    rt.update(|ui, _| {
        ui.settings_panel.open = true;
        ui.dispatch(UiAction::TogglePttCapture);
    });
    rt.frame(0.0);
    rt.key(KeyEvent {
        key: Key::Text("P".to_owned()),
        mods: Mods {
            ctrl: true,
            shift: true,
            cmd: true,
            ..Mods::NONE
        },
    });
    rt.frame(0.0);
    assert!(!rt.state.settings_panel.ptt_capture_active);
    assert_eq!(
        rt.state.settings_panel.draft.audio.ptt_shortcut.as_deref(),
        Some("Ctrl+Shift+P")
    );
    assert!(rt.state.settings_panel.dirty);

    rt.update(|ui, _| {
        ui.dispatch(UiAction::TogglePttCapture);
    });
    rt.frame(0.0);
    rt.key(KeyEvent::from(Key::Escape));
    rt.frame(0.0);
    assert!(!rt.state.settings_panel.ptt_capture_active);
}

#[test]
fn setup_wizard_ptt_capture_and_escape_cancellation() {
    let mut state = AppState::default();
    state.setup_wizard = emumble_app::state::SetupWizardState::opened_from(&state.settings);
    state.setup_wizard.step = emumble_app::state::SetupWizardStep::Voice;
    let mut rt = shell_runtime(state);
    rt.hooks.on_key_capture = Some(crate::app_shell::on_key_capture_shell);
    rt.update(|ui, _| {
        ui.dispatch(UiAction::ToggleSetupWizardPttCapture);
    });
    rt.frame(0.0);
    rt.key(KeyEvent {
        key: Key::Text("P".to_owned()),
        mods: Mods::CTRL,
    });
    rt.frame(0.0);
    assert!(!rt.state.setup_wizard.ptt_capture_active);
    assert_eq!(
        rt.state.setup_wizard.draft.audio.ptt_shortcut.as_deref(),
        Some("Ctrl+P")
    );

    rt.update(|ui, _| {
        ui.dispatch(UiAction::ToggleSetupWizardPttCapture);
    });
    rt.frame(0.0);
    rt.key(KeyEvent::from(Key::Escape));
    rt.frame(0.0);
    assert!(!rt.state.setup_wizard.ptt_capture_active);
    assert_eq!(
        rt.state.setup_wizard.draft.audio.ptt_shortcut.as_deref(),
        Some("Ctrl+P")
    );
}
