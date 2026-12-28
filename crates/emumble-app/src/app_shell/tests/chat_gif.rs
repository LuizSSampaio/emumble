use std::fs;

use emumble_app::state::{AppState, UiAction};
use emumble_core::{AppEvent, BackendCommand, ChatTarget, SanitizedTextMessage};
use rune::{FileDialogKind, Runtime};

use super::chat_support::{ANIMATED_GIF, snapshot};
use super::helpers::shell_runtime;

const DT: f64 = 1.0 / 60.0;

fn gif_runtime(image_message_length: Option<u32>) -> Runtime<AppState> {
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
fn sent_gifs_are_encoded_echoed_and_rendered_as_inline_images() {
    let mut rt = gif_runtime(Some(8_192));
    assert!(rt.state.dispatch(UiAction::SendChatImage {
        bytes: ANIMATED_GIF.to_vec(),
    }));
    let commands = rt.state.take_pending_commands();
    let BackendCommand::SendTextMessage { target, html } = &commands[0] else {
        panic!("expected SendTextMessage, got {commands:?}");
    };
    assert_eq!(commands.len(), 1);
    assert_eq!(target.channels, vec![4]);
    assert!(html.starts_with("<img src=\"data:image/gif;base64,"));
    assert!(html.ends_with("\"/>"));

    let message = rt.state.chat_messages.back().expect("local echo");
    assert_eq!(&message.html, html);
    let sources = emumble_mumble::extract_image_sources(&message.html);
    assert_eq!(sources.len(), 1);
    let (mime, bytes) =
        emumble_mumble::decode_image_data_uri(&sources[0]).expect("valid gif data uri");
    assert_eq!(mime, "image/gif");
    assert_eq!(bytes, ANIMATED_GIF);

    rt.frame(DT);
    let image = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("chat-image-0-0"))
        .expect("sent gif should render");
    assert_eq!(image.role, "img");
}

#[test]
fn gif_picker_sends_a_gif_file() {
    let path = std::env::temp_dir().join(format!("emumble-chat-gif-{}.gif", std::process::id()));
    fs::write(&path, ANIMATED_GIF).expect("write test gif");
    let mut rt = gif_runtime(Some(8_192));
    rt.click("chat-attach-gif-button");
    rt.frame(DT);
    let (kind, options) = rt.file_dialog().expect("gif picker should open");
    assert_eq!(kind, FileDialogKind::Open);
    assert!(
        options
            .filters
            .iter()
            .any(|(name, exts)| name == "GIFs" && exts == &vec!["gif".to_owned()])
    );
    rt.resolve_file_dialog(Some(path.clone())).expect("answer");
    rt.frame(DT);
    let _ = fs::remove_file(&path);

    assert_eq!(rt.state.chat_messages.len(), 1);
    let commands = rt.state.take_pending_commands();
    assert!(matches!(
        commands.as_slice(),
        [BackendCommand::SendTextMessage { html, .. }]
            if html.starts_with("<img src=\"data:image/gif;base64,")
    ));
}

#[test]
fn incoming_gif_messages_from_normal_mumble_clients_render() {
    let uri = emumble_mumble::encode_image_data_uri("image/gif", ANIMATED_GIF)
        .expect("canonical gif data uri");
    let raw = format!("<p>look</p><img src=\"{uri}\"/>");
    let (html, spans) = emumble_mumble::sanitize_and_parse(&raw, true);
    let mut rt = gif_runtime(None);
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
    let keys: Vec<_> = rt
        .elements()
        .into_iter()
        .filter_map(|el| el.key)
        .filter(|key| key.starts_with("chat-image-"))
        .collect();
    assert_eq!(keys, vec!["chat-image-0-0".to_owned()]);
    let message = rt.state.chat_messages.back().expect("incoming gif");
    assert_eq!(
        emumble_mumble::extract_image_sources(&message.html),
        vec![uri]
    );
}

#[test]
fn incoming_gif_with_unsafe_markup_is_still_sanitized() {
    let uri = emumble_mumble::encode_image_data_uri("image/gif", ANIMATED_GIF)
        .expect("canonical gif data uri");
    let raw = format!("<img src=\"{uri}\" onerror=\"boom()\"/><script>alert(1)</script>");
    let (html, spans) = emumble_mumble::sanitize_and_parse(&raw, true);
    assert!(!html.contains("onerror"));
    assert!(!html.contains("script"));
    assert_eq!(emumble_mumble::extract_image_sources(&html), vec![uri]);
    assert!(spans.is_empty());
}
