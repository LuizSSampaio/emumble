//! Headless tests for chat messages, links, inline images, image viewer, and video stage context menus.

use emumble_app::state::{AppState, ChatTab, StageLayout, UiAction};
use emumble_core::{
    AppEvent, ChatTarget, SanitizedTextMessage, VdoChannelStreamDto, VdoRoleDto, VdoStreamInfoDto,
    VdoStreamStateDto,
};
use rune::Runtime;

use super::chat_support::{TINY_PNG, snapshot, user};
use super::helpers::{click_key, element_keys, shell_runtime};

const DT: f64 = 1.0 / 60.0;

fn rt_with_chat() -> Runtime<AppState> {
    let mut snap = snapshot(1, 4, Some(5_000), Some(8_192));
    snap.users.push(user(2, "bob", 4));
    let mut state = AppState::default();
    state.apply_event(AppEvent::ServerSynced(snap));
    let mut rt = shell_runtime(state);
    rt.frame(0.0);
    rt
}

fn push_msg(rt: &mut Runtime<AppState>, actor: u32, raw_html: &str) {
    let (html, spans) = emumble_mumble::sanitize_and_parse(raw_html, true);
    rt.update(|state, _| {
        state.apply_event(AppEvent::TextMessageReceived(SanitizedTextMessage {
            actor_session: Some(actor),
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

fn right_click_key(rt: &mut Runtime<AppState>, key: &str) {
    let el = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"));
    let (x, y) = (el.rect[0] + el.rect[2] * 0.5, el.rect[1] + el.rect[3] * 0.5);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(DT);
}

fn pick(rt: &mut Runtime<AppState>, id: &str) {
    click_key(rt, &format!("popup-menu-item-{id}"));
    rt.frame(DT);
}

#[test]
fn chat_message_and_link_selection_menus_work() {
    let mut rt = rt_with_chat();
    let board = rune::clipboard::memory();
    rt.use_clipboard(&board);
    push_msg(&mut rt, 2, "<p>hello https://example.org world</p>");

    right_click_key(&mut rt, "chat-span-0-0-0");
    assert!(element_keys(&rt).contains("popup-menu-item-chat-copy-message"));
    pick(&mut rt, "chat-copy-message");
    assert_eq!(
        board.text().as_deref().map(String::as_str),
        Some("hello https://example.org world")
    );

    right_click_key(&mut rt, "chat-span-0-0-0");
    pick(&mut rt, "chat-quote-message");
    assert_eq!(
        rt.state.chat.composer,
        "> bob: hello https://example.org world "
    );

    right_click_key(&mut rt, "chat-span-0-0-0");
    pick(&mut rt, "chat-copy-sender");
    assert_eq!(board.text().as_deref().map(String::as_str), Some("bob"));

    right_click_key(&mut rt, "chat-span-0-0-1");
    assert!(element_keys(&rt).contains("popup-menu-item-chat-open-link"));
    pick(&mut rt, "chat-copy-link");
    assert_eq!(
        board.text().as_deref().map(String::as_str),
        Some("https://example.org")
    );

    right_click_key(&mut rt, "chat-span-0-0-1");
    pick(&mut rt, "chat-open-link");
    assert_eq!(
        rt.take_url_requests(),
        vec!["https://example.org".to_owned()]
    );

    right_click_key(&mut rt, "chat-span-0-0-0");
    pick(&mut rt, "chat-message-sender");
    assert_eq!(rt.state.chat.active_tab, ChatTab::Private(2));
}

#[test]
fn inline_image_and_viewer_lightbox_context_menus_work() {
    let mut rt = rt_with_chat();
    let board = rune::clipboard::memory();
    rt.use_clipboard(&board);
    let uri = emumble_mumble::encode_image_data_uri("image/png", TINY_PNG).expect("data uri");
    rt.update(|state, _| {
        state.apply_event(AppEvent::TextMessageReceived(SanitizedTextMessage {
            actor_session: Some(2),
            target: ChatTarget {
                channels: vec![4],
                ..ChatTarget::default()
            },
            html: format!("<img src=\"{uri}\"/>"),
            spans: Vec::new(),
        }));
    });
    for _ in 0..20 {
        rt.frame(DT);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }

    right_click_key(&mut rt, "chat-image-0-0");
    let keys = element_keys(&rt);
    assert!(keys.contains("popup-menu-item-open-image-viewer"));
    assert!(keys.contains("popup-menu-item-save-image-as"));
    assert!(keys.contains("popup-menu-item-copy-image"));
    pick(&mut rt, "open-image-viewer");
    assert!(rt.state.chat.image_viewer.is_some());

    right_click_key(&mut rt, "image-viewer-viewport");
    pick(&mut rt, "zoom-in");
    assert_eq!(
        rt.state.chat.image_viewer.as_ref().unwrap().zoom_percent(),
        125
    );
    right_click_key(&mut rt, "image-viewer-viewport");
    pick(&mut rt, "rotate-cw");
    assert_eq!(
        rt.state
            .chat
            .image_viewer
            .as_ref()
            .unwrap()
            .rotation_degrees(),
        90
    );
    right_click_key(&mut rt, "image-viewer-viewport");
    pick(&mut rt, "reset-view");
    assert_eq!(
        rt.state.chat.image_viewer.as_ref().unwrap().zoom_percent(),
        100
    );
    right_click_key(&mut rt, "image-viewer-viewport");
    pick(&mut rt, "close-viewer");
    assert!(rt.state.chat.image_viewer.is_none());
}

#[test]
fn chat_tab_area_stream_card_and_video_stage_context_menus_work() {
    let mut rt = rt_with_chat();
    let board = rune::clipboard::memory();
    rt.use_clipboard(&board);
    push_msg(&mut rt, 2, "<p>one</p>");
    rt.update(|state, _| {
        state.chat.record_incoming(&ChatTab::Server);
        state.vdo_channel_streams.insert(
            4,
            vec![VdoChannelStreamDto {
                stream_id: "remote-1".to_owned(),
                channel_id: 4,
                publisher_session: Some(2),
                publisher_name: Some("bob".to_owned()),
                label: "Bob Screen".to_owned(),
                quality_summary: "720p30".to_owned(),
                has_audio: true,
                password_protected: false,
                unlocked: true,
                subscribed: false,
                local_owned: false,
                invite_url: "https://vdo.ninja/?view=remote-1".to_owned(),
                audio_gain_millis: 1_000,
                audio_muted: false,
            }],
        );
        state.vdo_streams.insert(
            "local-1".to_owned(),
            VdoStreamInfoDto {
                stream_id: "local-1".to_owned(),
                room_id: "room".to_owned(),
                label: "My Display".to_owned(),
                peer_id: None,
                publisher_name: Some("alice".to_owned()),
                role: VdoRoleDto::Publish,
                state: VdoStreamStateDto::Active,
                channel_id: Some(4),
                has_audio: true,
                password_protected: false,
                video_codec: None,
                width: None,
                height: None,
                generation: None,
            },
        );
    });
    rt.frame(DT);

    right_click_key(&mut rt, "chat-tab-server");
    click_key(&mut rt, "context-chat-tab-read");
    rt.frame(DT);
    assert_eq!(rt.state.chat.unread_for(&ChatTab::Server), 0);

    right_click_key(&mut rt, "chat-tab-channel-4");
    click_key(&mut rt, "context-chat-tab-clear");
    rt.frame(DT);
    assert!(rt.state.chat_messages.is_empty());

    right_click_key(&mut rt, "vdo-stream-card-remote-1");
    click_key(&mut rt, "context-stream-copy-link");
    rt.frame(DT);
    assert_eq!(
        board.text().as_deref().map(String::as_str),
        Some("https://vdo.ninja/?view=remote-1")
    );

    rt.update(|state, _| {
        assert!(state.dispatch(UiAction::OpenContextMenu(
            emumble_app::state::ContextTarget::VideoTile("local-1".to_owned())
        )));
    });
    rt.frame(DT);
    click_key(&mut rt, "context-tile-pause-preview");
    rt.frame(DT);
    assert!(rt.state.stage.local_preview_paused);

    rt.update(|state, _| {
        assert!(state.dispatch(UiAction::OpenContextMenu(
            emumble_app::state::ContextTarget::VideoStage
        )));
    });
    rt.frame(DT);
    click_key(&mut rt, "context-stage-focus");
    rt.frame(DT);
    assert_eq!(rt.state.stage.layout, StageLayout::Focus);
}
