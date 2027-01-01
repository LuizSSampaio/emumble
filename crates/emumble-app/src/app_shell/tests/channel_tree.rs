use emumble_app::state::{AppState, ContextTarget, UiAction};
use emumble_core::{AppEvent, AudioMeterDto};
use rune::Runtime;

use super::chat_support::{snapshot, user};
use super::helpers::{click_key, element_keys, shell_runtime};

fn channel_rt() -> Runtime<AppState> {
    let mut rt = shell_runtime(AppState::default());
    rt.update(|state, _| {
        assert!(state.apply_event(AppEvent::ServerSynced(snapshot(1, 4, Some(500), None,))));
    });
    rt.frame(0.0);
    rt
}

fn rect(rt: &Runtime<AppState>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"))
        .rect
}

#[test]
fn local_speaking_highlights_only_the_own_user() {
    let mut rt = shell_runtime(AppState::default());
    rt.update(|state, _| {
        let mut snap = snapshot(1, 4, Some(500), None);
        snap.users.push(user(2, "bob", 4));
        assert!(state.apply_event(AppEvent::ServerSynced(snap)));
        assert!(
            state.apply_event(AppEvent::AudioMeterUpdated(AudioMeterDto {
                transmitting: true,
                ..AudioMeterDto::default()
            }))
        );
    });
    rt.frame(0.0);
    let keys = element_keys(&rt);
    assert!(keys.contains("user-speaking-1"));
    assert!(!keys.contains("user-speaking-2"));

    rt.update(|state, _| {
        assert!(state.apply_event(AppEvent::AudioMeterUpdated(AudioMeterDto::default())));
        assert!(!state.is_session_speaking(1));
    });
    rt.frame(0.0);
    rt.settle_all();
    rt.frame(0.0);
    assert!(!element_keys(&rt).contains("user-speaking-1"));
}

#[test]
fn channel_info_opens_from_context_menu_instead_of_inline_button() {
    let mut rt = channel_rt();
    let keys = element_keys(&rt);
    assert!(!keys.contains("channel-info-4"));
    assert!(!keys.contains("channel-info-card-4"));
    assert!(keys.contains("channel-users-4"));

    rt.update(|state, _| {
        assert!(state.dispatch(UiAction::OpenContextMenu(ContextTarget::Channel(4))));
    });
    rt.frame(0.0);
    let keys = element_keys(&rt);
    assert!(keys.contains("context-channel-info"));

    click_key(&mut rt, "context-channel-info");
    assert_eq!(rt.state.channel_tree.info_channel, Some(4));
    assert!(rt.state.context_menu.is_none());
    let keys = element_keys(&rt);
    assert!(keys.contains("channel-info-card-4"));
    assert!(keys.contains("channel-description-4"));
    assert!(rt.find("context-channel-info").is_none());
}

#[test]
fn channel_user_count_is_pinned_to_the_right_edge() {
    let rt = channel_rt();
    let row = rect(&rt, "channel-row-4");
    let badge = rect(&rt, "channel-users-4");
    let row_right = row[0] + row[2];
    let badge_right = badge[0] + badge[2];
    assert!(
        (row_right - badge_right).abs() <= 16.0,
        "user count should sit at the right edge: row right {row_right}, badge right {badge_right}"
    );
    assert!(badge[0] > row[0] + row[2] * 0.5);
}

#[test]
fn channel_row_has_no_left_button() {
    let mut rt = channel_rt();
    let keys = element_keys(&rt);
    assert!(!keys.contains("channel-toggle-4"));
    assert!(!keys.contains("channel-toggle-4-icon"));
    assert!(keys.contains("channel-row-4"));
    assert!(keys.contains("channel-name-4"));

    click_key(&mut rt, "channel-row-4");
    assert_eq!(rt.state.channel_tree.selected_channel, Some(4));
}

#[test]
fn right_clicking_channel_opens_floating_context_menu_at_pointer() {
    let mut rt = channel_rt();
    let row = rect(&rt, "channel-row-4");
    let click_x = row[0] + row[2] * 0.6;
    let click_y = row[1] + row[3] * 0.5;
    rt.secondary_down(click_x, click_y);
    rt.secondary_up(click_x, click_y);
    rt.frame(0.0);

    let menu_state = rt
        .state
        .context_menu
        .as_ref()
        .expect("right click should open menu");
    assert_eq!(menu_state.target, ContextTarget::Channel(4));
    assert!((menu_state.position[0] - click_x).abs() < 1.0);
    assert!((menu_state.position[1] - click_y).abs() < 1.0);

    let menu = rect(&rt, "context-menu");
    assert!((menu[0] - click_x).abs() <= 8.0, "menu x {}", menu[0]);
    assert!(
        (menu[1] - click_y).abs() <= 8.0 || ((menu[1] + menu[3]) - click_y).abs() <= 8.0,
        "menu should open at pointer: menu {menu:?}, pointer ({click_x}, {click_y})"
    );
    assert!(
        menu[2] >= 220.0 && menu[2] <= 260.0,
        "menu width {}",
        menu[2]
    );
    assert!(
        menu[1] < 600.0,
        "menu should not be a bottom panel: {menu:?}"
    );
}
