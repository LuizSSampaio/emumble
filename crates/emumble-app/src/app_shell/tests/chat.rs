//! Regression tests for the interactive chat composer and incoming message log.

use emumble_app::state::AppState;
use emumble_core::{
    AppEvent, BackendCommand, ChatTarget, RichTextBlock, RichTextBlockKind, RichTextSpan,
    RichTextStyle, SanitizedTextMessage,
};
use rune::{Key, KeyEvent, Runtime};

use super::helpers::shell_runtime;

const DT: f64 = 1.0 / 60.0;

fn chat_runtime() -> Runtime<AppState> {
    let mut rt = shell_runtime(AppState::default());
    rt.frame(0.0);
    rt
}

fn composer_element(rt: &Runtime<AppState>) -> rune::ElementInfo {
    rt.elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("chat-composer-text"))
        .expect("chat composer input should render")
}

#[test]
fn chat_composer_accepts_clicks_keyboard_input_and_sends_with_button_or_enter() {
    let mut rt = chat_runtime();
    let composer = composer_element(&rt);
    assert_eq!(composer.role, "textbox");
    let [_, _, w, h] = composer.rect;
    assert!(w > 0.0 && h > 0.0, "composer input has no clickable area");

    rt.click("chat-composer-text");
    rt.frame(DT);
    for ch in "hello team".chars() {
        rt.key(KeyEvent::from(Key::Text(ch.to_string())));
        rt.frame(DT);
    }
    assert_eq!(rt.state.chat.composer, "hello team");
    assert_eq!(rt.state.chat.composer_edit().text, "hello team");

    rt.click("chat-send-button");
    rt.frame(DT);
    let commands = rt.state.take_pending_commands();
    assert!(commands.iter().any(|cmd| matches!(
        cmd,
        BackendCommand::SendTextMessage { target, html }
            if target.channels == vec![0] && html == "hello team"
    )));
    assert!(rt.state.chat.composer.is_empty());
    assert!(rt.state.chat.composer_edit().text.is_empty());

    rt.click("chat-composer-text");
    rt.frame(DT);
    for ch in "enter sends".chars() {
        rt.key(KeyEvent::from(Key::Text(ch.to_string())));
        rt.frame(DT);
    }
    rt.key(KeyEvent::from(Key::Enter));
    rt.frame(DT);
    let commands = rt.state.take_pending_commands();
    assert!(commands.iter().any(|cmd| matches!(
        cmd,
        BackendCommand::SendTextMessage { html, .. } if html == "enter sends"
    )));
    assert!(rt.state.chat.composer.is_empty());
}

#[test]
fn incoming_chat_messages_render_in_the_active_conversation() {
    let mut rt = chat_runtime();
    rt.update(|state, _| {
        state.apply_event(AppEvent::TextMessageReceived(SanitizedTextMessage {
            actor_session: Some(7),
            target: ChatTarget {
                channels: vec![0],
                ..ChatTarget::default()
            },
            html: "<p>hello from server</p>".to_owned(),
            spans: vec![RichTextBlock {
                kind: RichTextBlockKind::Paragraph,
                spans: vec![RichTextSpan {
                    text: "hello from server".to_owned(),
                    style: RichTextStyle::default(),
                    link_href: None,
                }],
            }],
        }));
    });
    rt.frame(DT);
    let message = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("chat-span-0-0-0"))
        .expect("incoming chat message should render");
    assert_eq!(message.text.as_deref(), Some("hello from server"));
    assert_eq!(rt.state.chat.unread_total(), 0);
}
