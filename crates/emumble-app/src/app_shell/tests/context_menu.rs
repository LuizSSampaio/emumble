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
