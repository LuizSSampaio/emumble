//! Headless tests for top bar icon-only controls, hover labels, and disconnect.

use emumble_app::state::AppState;
use emumble_core::{BackendCommand, ConnectionPhase};
use rune::{ElementInfo, Runtime};

use super::helpers::{click_key, shell_runtime};

const TOP_BAR_BUTTONS: [(&str, &str); 6] = [
    ("connect-bookmarks-button", "Connect / Bookmarks"),
    ("self-mute-button", "Self Mute"),
    ("self-deafen-button", "Self Deafen"),
    ("share-screen-button", "Share Screen"),
    ("disconnect-button", "Disconnect"),
    ("settings-button", "Settings"),
];

fn element<'a>(elements: &'a [ElementInfo], key: &str) -> &'a ElementInfo {
    elements
        .iter()
        .find(|el| el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"))
}

fn assert_icon_only_top_bar_button(rt: &Runtime<AppState>, key: &str, label: &str) {
    let elements = rt.elements();
    let idx = elements
        .iter()
        .position(|el| el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing button {key}"));
    let button = &elements[idx];
    assert_eq!(button.role, "button");
    assert_eq!(button.label.as_deref(), Some(label));
    assert_eq!(button.help.as_deref(), Some(label));
    assert!(button.text.is_none(), "{key} must not render visible text");
    let children: Vec<&ElementInfo> = elements
        .iter()
        .filter(|el| el.parent == Some(idx))
        .collect();
    assert_eq!(children.len(), 1, "{key} should contain only its icon");
    assert_eq!(children[0].role, "icon", "{key} child should be an icon");
}

#[test]
fn top_bar_controls_are_icons_with_delayed_hover_labels() {
    let mut rt = shell_runtime(AppState::default());
    rt.frame(0.0);

    for (key, label) in TOP_BAR_BUTTONS {
        assert_icon_only_top_bar_button(&rt, key, label);
    }

    let rect = element(&rt.elements(), "settings-button").rect;
    let (x, y) = (rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5);
    rt.pointer_move(x, y);
    rt.frame(0.0);
    rt.frame(0.49);
    assert!(rt.help_tooltip().is_none(), "label must wait while resting");
    rt.frame(0.02);
    assert_eq!(
        rt.help_tooltip().map(|(text, _)| text),
        Some("Settings"),
        "hover label should appear after the rest delay"
    );

    click_key(&mut rt, "self-mute-button");
    assert_icon_only_top_bar_button(&rt, "self-mute-button", "Unmute");
}

#[test]
fn disconnect_button_queues_disconnect_command() {
    let mut rt = shell_runtime(AppState {
        connection_phase: ConnectionPhase::Connected,
        ..AppState::default()
    });
    rt.frame(0.0);
    click_key(&mut rt, "disconnect-button");
    let commands = rt.state.take_pending_commands();
    assert!(
        matches!(commands.as_slice(), [BackendCommand::Disconnect]),
        "disconnect button should queue BackendCommand::Disconnect, got {commands:?}"
    );
}
