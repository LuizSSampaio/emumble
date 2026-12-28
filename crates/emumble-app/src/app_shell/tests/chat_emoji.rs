use emumble_app::state::{AppState, UiAction};
use emumble_core::{AppEvent, BackendCommand};
use rune::{Key, KeyEvent, Runtime};

use super::chat_support::snapshot;
use super::helpers::shell_runtime;

const DT: f64 = 1.0 / 60.0;

fn emoji_runtime() -> Runtime<AppState> {
    let mut state = AppState::default();
    state.apply_event(AppEvent::ServerSynced(snapshot(
        1,
        4,
        Some(500),
        Some(8_192),
    )));
    let mut rt = shell_runtime(state);
    rt.frame(0.0);
    rt
}

fn has_key(rt: &Runtime<AppState>, wanted: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|el| el.key.as_deref() == Some(wanted) && !el.exiting)
}

fn element(rt: &Runtime<AppState>, key: &str) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(key) && !el.exiting)
        .unwrap_or_else(|| panic!("missing element {key}"))
}

#[test]
fn emoji_picker_toggles_and_inserts_unicode_emoji_into_composer() {
    let mut rt = emoji_runtime();
    assert!(!has_key(&rt, "chat-emoji-picker"));

    rt.click("chat-emoji-button");
    rt.frame(DT);
    assert!(rt.state.chat.emoji_picker_open);
    assert!(has_key(&rt, "chat-emoji-picker"));
    assert!(has_key(&rt, "chat-emoji-smile"));

    rt.click("chat-emoji-smile");
    rt.frame(DT);
    assert_eq!(rt.state.chat.composer, "😀");
    assert_eq!(rt.state.chat.composer_edit().text, "😀");

    rt.click("chat-emoji-party");
    rt.frame(DT);
    assert_eq!(rt.state.chat.composer, "😀🎉");
    assert_eq!(rt.state.chat.composer_edit().text, "😀🎉");

    rt.click("chat-send-button");
    rt.frame(DT);
    let commands = rt.state.take_pending_commands();
    assert!(
        commands.iter().any(|cmd| matches!(
            cmd,
            BackendCommand::SendTextMessage { target, html }
                if target.channels == vec![4] && html == "😀🎉"
        )),
        "emoji should be sent as raw UTF-8 text: {commands:?}"
    );
    let message = rt.state.chat_messages.back().expect("local echo");
    assert_eq!(message.html, "😀🎉");
    assert_eq!(message.spans[0].spans[0].text, "😀🎉");
    assert!(rt.state.chat.composer.is_empty());

    rt.click("chat-emoji-button");
    rt.frame(DT);
    assert!(!rt.state.chat.emoji_picker_open);
    assert!(!has_key(&rt, "chat-emoji-picker"));
}

#[test]
fn typed_emoji_and_unicode_text_stay_compatible_with_mumble_html() {
    let mut rt = emoji_runtime();
    rt.update(|state, _| {
        state.dispatch(UiAction::SetComposer("<😀 & 🎉>".to_owned()));
        state.dispatch(UiAction::SendChat);
    });
    rt.frame(DT);
    let commands = rt.state.take_pending_commands();
    assert!(
        commands.iter().any(|cmd| matches!(
            cmd,
            BackendCommand::SendTextMessage { target, html }
                if target.channels == vec![4] && html == "&lt;😀 &amp; 🎉&gt;"
        )),
        "emoji must survive HTML escaping: {commands:?}"
    );
    let message = rt.state.chat_messages.back().expect("local echo");
    assert_eq!(message.spans[0].spans[0].text, "<😀 & 🎉>");
}

#[test]
fn insert_emoji_action_ignores_empty_and_appends_to_existing_draft() {
    let mut state = AppState::default();
    state.dispatch(UiAction::SetComposer("hi ".to_owned()));
    assert!(state.dispatch(UiAction::InsertEmoji("👋".to_owned())));
    assert_eq!(state.chat.composer, "hi 👋");
    assert_eq!(state.chat.composer_edit().text, "hi 👋");
    assert!(!state.dispatch(UiAction::InsertEmoji(String::new())));
    assert_eq!(state.chat.composer, "hi 👋");
}

#[test]
fn emoji_picker_has_active_button_state_close_button_and_escape_dismiss() {
    let mut rt = emoji_runtime();
    let inactive_fill = element(&rt, "chat-emoji-button").fill;

    rt.click("chat-emoji-button");
    rt.frame(DT);
    let active = element(&rt, "chat-emoji-button");
    assert_ne!(
        active.fill, inactive_fill,
        "open picker should highlight button"
    );
    assert_eq!(active.help.as_deref(), Some("Close emoji picker"));
    assert!(has_key(&rt, "chat-emoji-header"));
    assert_eq!(
        element(&rt, "chat-emoji-title").text.as_deref(),
        Some("Emoji")
    );
    assert!(has_key(&rt, "chat-emoji-close"));

    rt.click("chat-emoji-close");
    rt.frame(DT);
    assert!(!rt.state.chat.emoji_picker_open);
    assert!(!has_key(&rt, "chat-emoji-picker"));
    for _ in 0..30 {
        rt.frame(DT);
    }
    assert_eq!(element(&rt, "chat-emoji-button").fill, inactive_fill);

    rt.click("chat-emoji-button");
    rt.frame(DT);
    assert!(rt.state.chat.emoji_picker_open);
    rt.key(KeyEvent::from(Key::Escape));
    rt.frame(DT);
    assert!(!rt.state.chat.emoji_picker_open);
    assert!(!has_key(&rt, "chat-emoji-picker"));
}
