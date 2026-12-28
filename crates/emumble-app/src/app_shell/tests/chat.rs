//! Regression tests for the interactive chat composer and incoming message log.

use emumble_app::state::{AppState, UiAction};
use emumble_core::{
    AppEvent, BackendCommand, ChatTarget, RichTextBlock, RichTextBlockKind, RichTextSpan,
    RichTextStyle, SanitizedTextMessage,
};
use rune::{Key, KeyEvent, Runtime};

use super::chat_support::snapshot;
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
fn composer_hides_counter_until_over_limit_and_is_icon_only() {
    let mut state = AppState::default();
    state.apply_event(AppEvent::ServerSynced(snapshot(1, 4, Some(5), None)));
    let mut rt = shell_runtime(state);
    rt.frame(0.0);

    let elements = rt.elements();
    assert!(
        elements
            .iter()
            .all(|el| el.key.as_deref() != Some("chat-length-warning")),
        "counter must stay hidden while within the limit"
    );
    assert!(elements.iter().all(|el| {
        !matches!(
            el.key.as_deref(),
            Some("chat-recall-older" | "chat-recall-newer")
        )
    }));
    let idx = elements
        .iter()
        .position(|el| el.key.as_deref() == Some("chat-send-button"))
        .expect("send button");
    let button = &elements[idx];
    assert_eq!(button.label.as_deref(), Some("Send"));
    assert_eq!(button.help.as_deref(), Some("Send"));
    assert!(button.text.is_none(), "send button must not render text");
    let children: Vec<_> = elements
        .iter()
        .filter(|el| el.parent == Some(idx))
        .collect();
    assert_eq!(children.len(), 1);
    assert_eq!(children[0].role, "icon");
    assert_eq!(children[0].key.as_deref(), Some("chat-send-button-icon"));

    rt.update(|s, _| {
        s.dispatch(UiAction::SetComposer("hello!".to_owned()));
    });
    rt.frame(DT);
    let warning = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("chat-length-warning"))
        .expect("over-limit warning should render");
    assert_eq!(warning.text.as_deref(), Some("6/5 characters — over limit"));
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

#[test]
fn sent_text_messages_echo_locally_and_render_with_sender() {
    use emumble_core::{AppEvent, MumbleServerConfig, MumbleServerSnapshot};

    let mut state = AppState::default();
    state.apply_event(AppEvent::ServerSynced(MumbleServerSnapshot {
        own_session: 1,
        config: MumbleServerConfig {
            allow_html: true,
            message_length: Some(500),
            ..MumbleServerConfig::default()
        },
        channels: vec![emumble_core::MumbleChannel {
            id: 4,
            parent_id: Some(0),
            name: "Lobby".to_owned(),
            description_html: None,
            description_spans: Vec::new(),
            links: Vec::new(),
            temporary: false,
            position: 0,
            max_users: 0,
            is_enter_restricted: false,
            can_enter: true,
        }],
        users: vec![emumble_core::MumbleUser {
            session: 1,
            user_id: None,
            name: "alice".to_owned(),
            channel_id: 4,
            self_mute: false,
            self_deaf: false,
            mute: false,
            deaf: false,
            suppress: false,
            priority_speaker: false,
            recording: false,
            comment_html: None,
            comment_spans: Vec::new(),
            cert_hash: None,
        }],
        permissions: vec![(0, 0x3ff)],
    }));
    let mut rt = shell_runtime(state);
    rt.frame(0.0);
    rt.update(|s, _| {
        s.dispatch(UiAction::SetComposer("hello team".to_owned()));
        s.dispatch(UiAction::SendChat);
    });
    rt.frame(DT);
    let commands = rt.state.take_pending_commands();
    assert!(commands.iter().any(|cmd| matches!(
        cmd,
        BackendCommand::SendTextMessage { target, html }
            if target.channels == vec![4] && html == "hello team"
    )));
    let message = rt.state.chat_messages.back().expect("local echo");
    assert_eq!(message.actor_session, Some(1));
    assert_eq!(message.target.channels, vec![4]);
    assert_eq!(message.spans[0].spans[0].text, "hello team");
    let rendered = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("chat-span-0-0-0"))
        .expect("sent message should render");
    assert_eq!(rendered.text.as_deref(), Some("hello team"));
    let sender = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("chat-message-sender-0"))
        .expect("sender label");
    assert!(
        sender
            .text
            .as_deref()
            .is_some_and(|t| t.starts_with("alice"))
    );
}

#[test]
fn composer_groups_media_controls_left_of_input_and_send_on_right() {
    let rt = chat_runtime();
    let elements = rt.elements();
    let find = |key: &str| {
        elements
            .iter()
            .find(|el| el.key.as_deref() == Some(key) && !el.exiting)
            .unwrap_or_else(|| panic!("missing element {key}"))
    };
    let emoji = find("chat-emoji-button");
    let image = find("chat-attach-image-button");
    let gif = find("chat-attach-gif-button");
    let input = find("chat-composer-text");
    let send = find("chat-send-button");

    let right = |el: &rune::ElementInfo| el.rect[0] + el.rect[2];
    assert!(
        emoji.rect[0] < image.rect[0],
        "emoji should precede image picker"
    );
    assert!(
        image.rect[0] < gif.rect[0],
        "image picker should precede gif picker"
    );
    assert!(
        right(emoji) <= input.rect[0],
        "emoji button should be left of input"
    );
    assert!(
        right(image) <= input.rect[0],
        "image button should be left of input"
    );
    assert!(
        right(gif) <= input.rect[0],
        "gif button should be left of input"
    );
    assert!(
        input.rect[0] >= right(gif),
        "input should sit right of media buttons"
    );
    assert!(
        send.rect[0] >= right(input),
        "send button should be right of input"
    );

    assert_eq!(find("chat-emoji-button-icon").role, "icon");
    assert_eq!(find("chat-attach-image-button-icon").role, "icon");
    assert_eq!(find("chat-attach-gif-button-icon").role, "icon");
}
