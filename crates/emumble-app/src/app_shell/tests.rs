//! Regression tests for the shell's Rune application state and view handlers.

use emumble_app::state::AppState;
use emumble_core::BackendCommand;
use rune::{Env, Key, KeyEvent, Mods, Runtime};

const DT: f64 = 1.0 / 60.0;

fn app_runtime() -> Runtime<AppState> {
    let spec = crate::shell_app_spec();
    let mut rt = Runtime::new(
        AppState::default(),
        spec.view,
        (1120.0, 720.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt
}

fn type_text(rt: &mut Runtime<AppState>, text: &str) {
    for ch in text.chars() {
        rt.key(KeyEvent::from(Key::Text(ch.to_string())));
        rt.frame(DT);
    }
}

fn replace_text(rt: &mut Runtime<AppState>, key: &str, text: &str) {
    rt.click(key);
    rt.frame(DT);
    rt.key(KeyEvent {
        key: Key::Command('a'),
        mods: Mods::CMD,
    });
    rt.frame(DT);
    type_text(rt, text);
}

#[test]
fn clicking_connect_bookmarks_button_opens_centered_popup() {
    let mut rt = app_runtime();
    rt.click("connect-bookmarks-button");
    rt.frame(DT);

    assert!(
        rt.state.bookmarks_open,
        "connect/bookmarks button should open the bookmarks modal"
    );
    let dialog = rt
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("bookmarks-modal"))
        .expect("bookmarks popup dialog should be rendered");
    let [x, y, width, height] = dialog.rect;
    assert!(
        width > 300.0 && height > 200.0,
        "popup should have real size: {dialog:?}"
    );
    let center = (x + width * 0.5, y + height * 0.5);
    assert!(
        (center.0 - 560.0).abs() < 24.0 && (center.1 - 360.0).abs() < 24.0,
        "connect popup should be centered in the window, got center {center:?} rect {dialog:?}"
    );
    assert!(
        rt.elements()
            .iter()
            .any(|element| element.key.as_deref() == Some("bookmarks-modal-backdrop")),
        "popup should render a dimmed backdrop"
    );
}

#[test]
fn quick_connect_accepts_typed_server_credentials() {
    let mut rt = app_runtime();
    rt.click("connect-bookmarks-button");
    rt.frame(DT);

    rt.click("quick-connect-host");
    rt.frame(DT);
    type_text(&mut rt, "voice.example.org");
    replace_text(&mut rt, "quick-connect-port", "64739");
    rt.click("quick-connect-username");
    rt.frame(DT);
    type_text(&mut rt, "alice");
    rt.click("quick-connect-password");
    rt.frame(DT);
    type_text(&mut rt, "secret");

    assert_eq!(rt.state.quick_connect.host, "voice.example.org");
    assert_eq!(rt.state.quick_connect.port, 64739);
    assert_eq!(rt.state.quick_connect.username, "alice");
    assert_eq!(rt.state.quick_connect.password, "secret");

    rt.click("quick-connect-button");
    rt.frame(DT);
    let commands = rt.state.take_pending_commands();
    assert!(matches!(
        commands.as_slice(),
        [BackendCommand::Connect {
            bookmark_id: None,
            username,
            password: Some(password),
            ..
        }] if username == "alice" && password == "secret"
    ));
}

#[test]
fn bookmark_popup_saves_multiple_usernames_and_connects_with_each() {
    let mut rt = app_runtime();
    rt.click("connect-bookmarks-button");
    rt.frame(DT);
    rt.click("bookmark-add-button");
    rt.frame(DT);

    rt.click("bookmark-editor-label");
    rt.frame(DT);
    type_text(&mut rt, "Guild Server");
    rt.click("bookmark-editor-host");
    rt.frame(DT);
    type_text(&mut rt, "voice.example.org");
    replace_text(&mut rt, "bookmark-editor-port", "64740");
    rt.click("bookmark-editor-username");
    rt.frame(DT);
    type_text(&mut rt, "alice");
    rt.click("bookmark-editor-password");
    rt.frame(DT);
    type_text(&mut rt, "alice-pass");

    rt.click("bookmark-editor-add-credential");
    rt.frame(DT);
    rt.click("bookmark-editor-credential-username-0");
    rt.frame(DT);
    type_text(&mut rt, "bob");
    rt.click("bookmark-editor-credential-password-0");
    rt.frame(DT);
    type_text(&mut rt, "bob-pass");
    rt.click("bookmark-editor-auto-connect");
    rt.frame(DT);
    rt.click("bookmark-editor-save");
    rt.frame(DT);

    assert!(rt.state.bookmark_editor.is_none());
    assert_eq!(rt.state.bookmarks.len(), 1);
    let bookmark = rt.state.bookmarks[0].clone();
    assert_eq!(bookmark.label, "Guild Server");
    assert_eq!(bookmark.host, "voice.example.org");
    assert_eq!(bookmark.port, 64740);
    assert_eq!(bookmark.username, "alice");
    assert_eq!(bookmark.password.as_deref(), Some("alice-pass"));
    assert!(bookmark.auto_connect);
    assert_eq!(bookmark.saved_credentials.len(), 1);
    assert_eq!(bookmark.saved_credentials[0].username, "bob");
    assert_eq!(
        bookmark.saved_credentials[0].password.as_deref(),
        Some("bob-pass")
    );
    let commands = rt.state.take_pending_commands();
    assert!(matches!(
        commands.as_slice(),
        [BackendCommand::AddBookmark(saved)] if saved.id == bookmark.id
    ));

    // The list shows one Connect button per saved username.
    rt.frame(DT);
    rt.click(&format!("bookmark-connect-{}-cred-1", bookmark.id));
    rt.frame(DT);
    let commands = rt.state.take_pending_commands();
    assert!(matches!(
        commands.as_slice(),
        [BackendCommand::Connect {
            bookmark_id: Some(id),
            username,
            password: Some(password),
            ..
        }] if *id == bookmark.id && username == "bob" && password == "bob-pass"
    ));
}
