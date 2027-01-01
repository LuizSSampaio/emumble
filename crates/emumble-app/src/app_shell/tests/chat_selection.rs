//! Regression tests for selectable and copyable chat message text.

use emumble_app::state::AppState;
use emumble_core::{
    AppEvent, ChatTarget, RichTextBlock, RichTextBlockKind, RichTextSpan, RichTextStyle,
    SanitizedTextMessage,
};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::chat_support::snapshot;
use super::helpers::shell_runtime;

const DT: f64 = 1.0 / 60.0;

fn chat_runtime() -> Runtime<AppState> {
    let mut state = AppState::default();
    state.apply_event(AppEvent::ServerSynced(snapshot(1, 4, Some(5_000), None)));
    let mut rt = shell_runtime(state);
    rt.frame(0.0);
    rt
}

fn incoming(rt: &mut Runtime<AppState>, raw: &str) {
    let (html, spans) = emumble_mumble::sanitize_and_parse(raw, true);
    rt.update(|state, _| {
        state.apply_event(AppEvent::TextMessageReceived(SanitizedTextMessage {
            actor_session: Some(2),
            target: ChatTarget {
                channels: vec![4],
                ..ChatTarget::default()
            },
            html,
            spans,
        }));
    });
    rt.frame(DT);
}

fn raw_message(rt: &mut Runtime<AppState>, spans: Vec<RichTextSpan>) {
    rt.update(|state, _| {
        state.apply_event(AppEvent::TextMessageReceived(SanitizedTextMessage {
            actor_session: Some(2),
            target: ChatTarget {
                channels: vec![4],
                ..ChatTarget::default()
            },
            html: String::new(),
            spans: vec![RichTextBlock {
                kind: RichTextBlockKind::Paragraph,
                spans,
            }],
        }));
    });
    rt.frame(DT);
}

fn plain(text: &str) -> RichTextSpan {
    RichTextSpan {
        text: text.to_owned(),
        style: RichTextStyle::default(),
        link_href: None,
    }
}

fn command(rt: &mut Runtime<AppState>, letter: char) {
    rt.key(KeyEvent {
        key: Key::Command(letter),
        mods: Mods::CMD,
    });
    rt.frame(DT);
}

fn rect(rt: &Runtime<AppState>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"))
        .rect
}

fn drag_across(rt: &mut Runtime<AppState>, key: &str) {
    let [x, y, w, h] = rect(rt, key);
    let cy = y + h * 0.5;
    rt.pointer_move(x + 1.0, cy);
    rt.pointer_down(x + 1.0, cy);
    rt.frame(DT);
    rt.pointer_move(x + w - 1.0, cy);
    rt.frame(DT);
    rt.pointer_up(x + w - 1.0, cy);
    rt.frame(DT);
}

#[test]
fn dragging_and_copying_a_chat_message_puts_its_text_on_the_clipboard() {
    let mut rt = chat_runtime();
    let board = rune::clipboard::memory();
    rt.use_clipboard(&board);
    incoming(&mut rt, "<p>hello from server</p>");

    drag_across(&mut rt, "chat-span-0-0-0");
    assert_eq!(rt.selected_text().as_deref(), Some("hello from server"));
    command(&mut rt, 'c');
    assert_eq!(
        board.text().as_deref().map(String::as_str),
        Some("hello from server")
    );
}

#[test]
fn select_all_and_copy_join_chat_messages_and_inline_spans_without_tabs() {
    let mut rt = chat_runtime();
    let board = rune::clipboard::memory();
    rt.use_clipboard(&board);
    raw_message(
        &mut rt,
        vec![
            plain("bold "),
            RichTextSpan {
                text: "middle".to_owned(),
                style: RichTextStyle {
                    bold: true,
                    ..RichTextStyle::default()
                },
                link_href: None,
            },
            plain(" end"),
        ],
    );
    incoming(&mut rt, "<p>second message</p>");

    command(&mut rt, 'a');
    command(&mut rt, 'c');
    assert_eq!(
        board.text().as_deref().map(String::as_str),
        Some("Server  (message 0)\nbold middle end\nServer  (message 1)\nsecond message")
    );
}

#[test]
fn dragging_across_a_inline_link_selects_its_text_without_opening_it() {
    let mut rt = chat_runtime();
    incoming(
        &mut rt,
        r#"<p><a href="https://target.test">target link</a></p>"#,
    );

    drag_across(&mut rt, "chat-span-0-0-0");
    assert_eq!(rt.selected_text().as_deref(), Some("target link"));
    assert!(rt.take_url_requests().is_empty());
}
