use std::fs;

use emumble_app::state::{AppState, UiAction};
use emumble_core::{
    AppEvent, BackendCommand, ChatTarget, RichTextBlock, RichTextBlockKind, RichTextSpan,
    RichTextStyle, SanitizedTextMessage,
};
use rune::{ClipboardContent, ClipboardImage, FileDialogKind, Key, KeyEvent, Mods, Runtime};

use super::chat_support::{TINY_PNG, snapshot};
use super::helpers::shell_runtime;

const DT: f64 = 1.0 / 60.0;

fn paste_shortcut() -> KeyEvent {
    let macos = cfg!(target_os = "macos");
    KeyEvent {
        key: Key::Command('v'),
        mods: Mods {
            cmd: true,
            ctrl: !macos,
            logo: macos,
            ..Mods::default()
        },
    }
}

fn clipboard_image() -> ClipboardImage {
    ClipboardImage::from_png(TINY_PNG.to_vec()).expect("valid tiny png")
}

fn settle_paste(rt: &mut Runtime<AppState>) {
    for _ in 0..3 {
        rt.frame(DT);
    }
}

fn image_runtime(image_message_length: Option<u32>) -> Runtime<AppState> {
    let mut state = AppState::default();
    state.apply_event(AppEvent::ServerSynced(snapshot(
        1,
        4,
        Some(5_000),
        image_message_length,
    )));
    let mut rt = shell_runtime(state);
    rt.frame(0.0);
    rt
}

#[test]
fn sent_images_are_encoded_echoed_locally_and_rendered() {
    let mut rt = image_runtime(Some(8_192));
    let mut sent = false;
    rt.update(|state, _| {
        sent = state.dispatch(UiAction::SendChatImage {
            bytes: TINY_PNG.to_vec(),
        });
    });
    assert!(sent);
    let commands = rt.state.take_pending_commands();
    let BackendCommand::SendTextMessage { target, html } = &commands[0] else {
        panic!("expected SendTextMessage, got {commands:?}");
    };
    assert_eq!(commands.len(), 1);
    assert_eq!(target.channels, vec![4]);
    assert!(html.starts_with("<img src=\"data:image/png;base64,"));
    assert!(html.ends_with("\"/>"));

    assert_eq!(rt.state.chat_messages.len(), 1);
    let message = rt.state.chat_messages.back().expect("local echo");
    assert_eq!(message.actor_session, Some(1));
    assert_eq!(message.target.channels, vec![4]);
    assert_eq!(&message.html, html);
    assert!(message.spans.is_empty());

    rt.frame(DT);
    let image = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("chat-image-0-0"))
        .expect("sent image should render");
    assert_eq!(image.role, "img");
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
fn oversized_and_invalid_images_are_rejected_without_sending() {
    let mut limited = image_runtime(Some(64));
    assert!(!limited.state.dispatch(UiAction::SendChatImage {
        bytes: TINY_PNG.to_vec(),
    }));
    assert!(limited.state.take_pending_commands().is_empty());
    assert!(limited.state.chat_messages.is_empty());
    assert!(
        limited
            .state
            .notifications
            .last()
            .is_some_and(|(_, msg)| msg.contains("limit"))
    );

    let mut invalid = image_runtime(None);
    assert!(!invalid.state.dispatch(UiAction::SendChatImage {
        bytes: b"not an image".to_vec(),
    }));
    assert!(invalid.state.take_pending_commands().is_empty());
    assert!(invalid.state.chat_messages.is_empty());
}

#[test]
fn incoming_image_messages_render_valid_images_only() {
    let uri = emumble_mumble::encode_image_data_uri("image/png", TINY_PNG).expect("data uri");
    let mut rt = image_runtime(None);
    rt.update(|state, _| {
        state.apply_event(AppEvent::TextMessageReceived(SanitizedTextMessage {
            actor_session: Some(2),
            target: ChatTarget {
                channels: vec![4],
                ..ChatTarget::default()
            },
            html: format!("<p>look</p><img src=\"{uri}\"/><img src=\"https://evil.test/x.png\"/>"),
            spans: vec![RichTextBlock {
                kind: RichTextBlockKind::Paragraph,
                spans: vec![RichTextSpan {
                    text: "look".to_owned(),
                    style: RichTextStyle::default(),
                    link_href: None,
                }],
            }],
        }));
    });
    rt.frame(DT);
    let keys: Vec<_> = rt
        .elements()
        .into_iter()
        .filter_map(|el| el.key)
        .filter(|key| key.starts_with("chat-image-"))
        .collect();
    assert_eq!(keys, vec!["chat-image-0-0".to_owned()]);
}

#[test]
fn attach_image_button_picks_a_file_and_sends_it() {
    let path = std::env::temp_dir().join(format!("emumble-chat-image-{}.png", std::process::id()));
    fs::write(&path, TINY_PNG).expect("write test png");
    let mut rt = image_runtime(Some(8_192));
    rt.click("chat-attach-image-button");
    rt.frame(DT);
    let (kind, options) = rt.file_dialog().expect("image picker should open");
    assert_eq!(kind, FileDialogKind::Open);
    assert!(
        options
            .filters
            .iter()
            .any(|(name, exts)| name == "Images" && exts.contains(&"png".to_owned()))
    );
    rt.resolve_file_dialog(Some(path.clone())).expect("answer");
    rt.frame(DT);
    let _ = fs::remove_file(&path);

    assert_eq!(rt.state.chat_messages.len(), 1);
    let commands = rt.state.take_pending_commands();
    assert!(matches!(
        commands.as_slice(),
        [BackendCommand::SendTextMessage { html, .. }] if html.starts_with("<img src=\"data:image/png;base64,")
    ));
}

#[test]
fn ctrl_v_pastes_clipboard_image_into_chat_and_still_pastes_text() {
    let board = rune::clipboard::memory();
    let mut rt = image_runtime(Some(8_192));
    rt.use_clipboard(&board);
    rt.frame(DT);
    rt.click("chat-composer-text");
    rt.frame(DT);

    board.set_content(ClipboardContent::new("").with_image(clipboard_image()));
    rt.key(paste_shortcut());
    settle_paste(&mut rt);

    assert_eq!(rt.state.chat_messages.len(), 1);
    let commands = rt.state.take_pending_commands();
    assert!(matches!(
        commands.as_slice(),
        [BackendCommand::SendTextMessage { target, html }]
            if target.channels == vec![4]
                && html.starts_with("<img src=\"data:image/png;base64,")
    ));

    board.set_content(ClipboardContent::new("hello from clipboard"));
    rt.key(paste_shortcut());
    settle_paste(&mut rt);
    assert_eq!(rt.state.chat.composer, "hello from clipboard");
    assert_eq!(rt.state.chat_messages.len(), 1);
    assert!(rt.state.take_pending_commands().is_empty());
}

#[test]
fn ctrl_v_pastes_image_when_no_composer_is_focused() {
    let board = rune::clipboard::memory();
    let mut rt = image_runtime(Some(8_192));
    rt.use_clipboard(&board);
    rt.frame(DT);

    board.set_content(ClipboardContent::new("").with_image(clipboard_image()));
    rt.key(paste_shortcut());
    settle_paste(&mut rt);

    assert_eq!(rt.state.chat_messages.len(), 1);
    let commands = rt.state.take_pending_commands();
    assert!(matches!(
        commands.as_slice(),
        [BackendCommand::SendTextMessage { target, html }]
            if target.channels == vec![4]
                && html.starts_with("<img src=\"data:image/png;base64,")
    ));
}
