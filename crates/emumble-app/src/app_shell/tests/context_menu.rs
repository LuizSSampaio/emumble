use emumble_app::state::{AppState, ContextTarget, UiAction};
use emumble_core::AppEvent;
use rune::{Key, KeyEvent, Runtime};

use super::chat_support::snapshot;
use super::helpers::shell_runtime;

fn menu_rt() -> Runtime<AppState> {
    let mut rt = shell_runtime(AppState::default());
    rt.update(|state, _| {
        assert!(state.apply_event(AppEvent::ServerSynced(snapshot(1, 4, Some(500), None))));
    });
    rt.frame(0.0);
    rt
}

fn rect(rt: &Runtime<AppState>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"))
        .rect
}

#[test]
fn user_context_menu_floats_at_pointer_and_dismisses_outside() {
    let mut rt = menu_rt();
    rt.update(|state, _| {
        assert!(state.dispatch(UiAction::OpenContextMenuAt {
            target: ContextTarget::User(1),
            position: [220.0, 180.0],
        }));
    });
    rt.frame(0.0);
    let menu = rect(&rt, "context-menu");
    assert!((menu[0] - 220.0).abs() <= 8.0, "menu x {}", menu[0]);
    assert!((menu[1] - 180.0).abs() <= 8.0, "menu y {}", menu[1]);
    assert!(
        menu[2] <= 260.0,
        "floating menu should not span the window: {menu:?}"
    );

    rt.pointer_down(900.0, 500.0);
    rt.pointer_up(900.0, 500.0);
    rt.frame(0.0);
    assert!(rt.state.context_menu.is_none());
}

#[test]
fn right_clicking_user_opens_menu_at_pointer() {
    let mut rt = menu_rt();
    let row = rect(&rt, "user-row-1");
    let click_x = row[0] + row[2] * 0.5;
    let click_y = row[1] + row[3] * 0.5;
    rt.secondary_down(click_x, click_y);
    rt.secondary_up(click_x, click_y);
    rt.frame(0.0);
    let menu_state = rt
        .state
        .context_menu
        .as_ref()
        .expect("right click should open user menu");
    assert_eq!(menu_state.target, ContextTarget::User(1));
    assert!((menu_state.position[0] - click_x).abs() < 1.0);
    assert!((menu_state.position[1] - click_y).abs() < 1.0);
    let menu = rect(&rt, "context-menu");
    assert!((menu[0] - click_x).abs() <= 8.0, "menu x {}", menu[0]);
    assert!(menu[2] <= 260.0, "menu should float: {menu:?}");
}

#[test]
fn context_menu_closes_on_escape() {
    let mut rt = menu_rt();
    rt.update(|state, _| {
        assert!(state.dispatch(UiAction::OpenContextMenuAt {
            target: ContextTarget::Channel(4),
            position: [300.0, 200.0],
        }));
    });
    rt.frame(0.0);
    rt.key(KeyEvent::from(Key::Escape));
    rt.frame(0.016);
    assert!(rt.state.context_menu.is_none());
}

#[test]
fn right_clicking_another_target_reposts_and_switches_menu_in_one_click() {
    let mut rt = menu_rt();
    let status_rect = rect(&rt, "server-channel-status");
    let sx = status_rect[0] + status_rect[2] * 0.5;
    let sy = status_rect[1] + status_rect[3] * 0.5;
    let user_row = rect(&rt, "user-row-1");
    rt.secondary_down(
        user_row[0] + user_row[2] * 0.5,
        user_row[1] + user_row[3] * 0.5,
    );
    rt.secondary_up(
        user_row[0] + user_row[2] * 0.5,
        user_row[1] + user_row[3] * 0.5,
    );
    rt.frame(0.016);
    assert_eq!(
        rt.state.context_menu.as_ref().expect("user menu").target,
        ContextTarget::User(1)
    );

    let menu_rect = rect(&rt, "context-menu");
    assert!(
        sx < menu_rect[0]
            || sx > menu_rect[0] + menu_rect[2]
            || sy < menu_rect[1]
            || sy > menu_rect[1] + menu_rect[3],
        "target ({sx}, {sy}) should sit outside menu {menu_rect:?}"
    );
    rt.secondary_down(sx, sy);
    rt.secondary_up(sx, sy);
    rt.frame(0.016);
    assert_eq!(
        rt.state
            .context_menu
            .as_ref()
            .expect("status menu after repost")
            .target,
        ContextTarget::ServerStatus
    );
}

#[test]
fn user_context_menu_copies_username_and_resets_volume() {
    let mut rt = menu_rt();
    let board = rune::clipboard::memory();
    rt.use_clipboard(&board);
    rt.update(|state, _| {
        assert!(state.dispatch(UiAction::SetLocalUserVolume {
            session: 1,
            gain_millis: 1_500,
        }));
        assert!(state.dispatch(UiAction::OpenContextMenu(ContextTarget::User(1))));
    });
    rt.frame(0.0);
    rt.click("context-copy-username");
    rt.frame(0.0);
    assert_eq!(board.text().as_deref().map(String::as_str), Some("alice"));
    assert!(rt.state.context_menu.is_none());

    rt.update(|state, _| {
        assert!(state.dispatch(UiAction::OpenContextMenu(ContextTarget::User(1))));
    });
    rt.frame(0.0);
    rt.click("context-volume-reset");
    rt.frame(0.0);
    assert_eq!(
        rt.state.local_user_controls.get(&1).unwrap().gain_millis,
        1_000
    );
}

#[test]
fn channel_and_tree_context_menus_copy_name_and_expand_collapse_all() {
    let mut rt = menu_rt();
    let board = rune::clipboard::memory();
    rt.use_clipboard(&board);
    rt.update(|state, _| {
        assert!(state.dispatch(UiAction::OpenContextMenu(ContextTarget::Channel(4))));
    });
    rt.frame(0.0);
    rt.click("context-copy-channel-name");
    rt.frame(0.0);
    assert_eq!(board.text().as_deref().map(String::as_str), Some("Lobby"));

    rt.update(|state, _| {
        assert!(state.dispatch(UiAction::OpenContextMenu(ContextTarget::ChannelTree)));
    });
    rt.frame(0.0);
    rt.click("context-expand-all-channels");
    rt.frame(0.0);
    assert!(rt.state.channel_tree.is_expanded(4));

    rt.update(|state, _| {
        assert!(state.dispatch(UiAction::OpenContextMenu(ContextTarget::ChannelTree)));
    });
    rt.frame(0.0);
    rt.click("context-collapse-all-channels");
    rt.frame(0.0);
    assert!(rt.state.channel_tree.expanded.is_empty());
}
