use emumble_app::state::AppState;
use rune::{ElementInfo, Runtime, tok};

use super::helpers::{click_key, shell_runtime};

fn icon(rt: &Runtime<AppState>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing icon {key}"))
}

#[test]
fn self_status_icons_switch_between_green_and_red() {
    let mut rt = shell_runtime(AppState::default());
    rt.frame(0.0);
    let mute = icon(&rt, "self-mute-icon");
    let deafen = icon(&rt, "self-deafen-icon");
    assert_eq!(mute.role, "icon");
    assert_eq!(deafen.role, "icon");
    assert_eq!(mute.text_color, Some(tok::accent(4, true)));
    assert_eq!(deafen.text_color, Some(tok::accent(4, true)));

    click_key(&mut rt, "self-mute-button");
    assert!(rt.state.self_muted);
    rt.frame(1.0);
    let mute = icon(&rt, "self-mute-icon");
    assert_eq!(mute.role, "icon");
    assert_eq!(mute.text_color, Some(tok::accent(2, true)));

    click_key(&mut rt, "self-deafen-button");
    assert!(rt.state.self_deafened);
    rt.frame(1.0);
    let deafen = icon(&rt, "self-deafen-icon");
    assert_eq!(deafen.role, "icon");
    assert_eq!(deafen.text_color, Some(tok::accent(2, true)));
}

#[test]
fn shell_controls_and_badges_include_icons() {
    let mut rt = shell_runtime(AppState::default());
    rt.frame(0.0);
    for key in [
        "connect-bookmarks-icon",
        "self-mute-icon",
        "self-deafen-icon",
        "share-screen-icon",
        "client-certificates-icon",
        "settings-button-icon",
        "channel-tree-icon",
        "channel-create-button-icon",
        "status-mic-icon",
    ] {
        let el = icon(&rt, key);
        assert_eq!(el.role, "icon", "{key} should render as an icon");
        assert!(
            el.rect[2] > 0.0 && el.rect[3] > 0.0,
            "{key} should be laid out"
        );
    }
}
