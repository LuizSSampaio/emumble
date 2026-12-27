//! Regression tests for the shell's Rune application state and view handlers.

use emumble_app::state::AppState;
use rune::{Env, Runtime};

#[test]
fn clicking_connect_bookmarks_button_dispatches_against_app_state() {
    let spec = crate::shell_app_spec();
    let mut rt = Runtime::new(
        AppState::default(),
        spec.view,
        (1120.0, 720.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);

    let button = rt
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("connect-bookmarks-button"))
        .expect("connect/bookmarks button should be rendered");
    let [x, y, width, height] = button.rect;
    let (cx, cy) = (x + width * 0.5, y + height * 0.5);
    rt.pointer_down(cx, cy);
    rt.pointer_up(cx, cy);
    rt.frame(0.0);

    assert!(
        rt.state.bookmarks_open,
        "connect/bookmarks button should open the bookmarks modal"
    );
}
