//! Headless tests for text-input field context menus across the shell and modals.

use emumble_app::state::{AppState, UiAction};
use emumble_core::{AppEvent, VdoChannelStreamDto};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::chat_support::{TINY_PNG, snapshot};
use super::helpers::{click_key, element_keys, open_settings, shell_runtime};

const DT: f64 = 1.0 / 60.0;

fn rt_with_server() -> Runtime<AppState> {
    let mut rt = shell_runtime(AppState::default());
    rt.update(|state, _| {
        assert!(state.apply_event(AppEvent::ServerSynced(snapshot(1, 4, Some(500), None))));
    });
    rt.frame(0.0);
    rt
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

fn pick_menu_item(rt: &mut Runtime<AppState>, id: &str) {
    click_key(rt, &format!("popup-menu-item-{id}"));
    rt.frame(DT);
}

#[test]
fn chat_composer_context_menu_supports_edit_clipboard_and_send_actions() {
    let mut rt = rt_with_server();
    let board = rune::clipboard::memory();
    rt.use_clipboard(&board);

    click_key(&mut rt, "chat-composer-text");
    for ch in "hello".chars() {
        rt.key(KeyEvent::from(Key::Text(ch.to_string())));
        rt.frame(DT);
    }
    assert_eq!(rt.state.chat.composer, "hello");

    right_click_key(&mut rt, "chat-composer-text");
    assert!(element_keys(&rt).contains("popup-menu-item-undo"));
    pick_menu_item(&mut rt, "select-all");
    right_click_key(&mut rt, "chat-composer-text");
    pick_menu_item(&mut rt, "copy");
    assert_eq!(board.text().as_deref().map(String::as_str), Some("hello"));

    right_click_key(&mut rt, "chat-composer-text");
    pick_menu_item(&mut rt, "cut");
    assert_eq!(rt.state.chat.composer, "");
    assert_eq!(board.text().as_deref().map(String::as_str), Some("hello"));

    right_click_key(&mut rt, "chat-composer-text");
    pick_menu_item(&mut rt, "undo");
    assert_eq!(rt.state.chat.composer, "hello");
    right_click_key(&mut rt, "chat-composer-text");
    pick_menu_item(&mut rt, "redo");
    assert_eq!(rt.state.chat.composer, "");

    right_click_key(&mut rt, "chat-composer-text");
    pick_menu_item(&mut rt, "paste");
    assert_eq!(rt.state.chat.composer, "hello");

    right_click_key(&mut rt, "chat-composer-text");
    pick_menu_item(&mut rt, "select-all");
    right_click_key(&mut rt, "chat-composer-text");
    pick_menu_item(&mut rt, "delete");
    assert_eq!(rt.state.chat.composer, "");

    board.set_text("ship it");
    right_click_key(&mut rt, "chat-composer-text");
    pick_menu_item(&mut rt, "paste");
    assert_eq!(rt.state.chat.composer, "ship it");

    right_click_key(&mut rt, "chat-composer-text");
    pick_menu_item(&mut rt, "clear");
    assert_eq!(rt.state.chat.composer, "");

    board.set_text("via menu");
    right_click_key(&mut rt, "chat-composer-text");
    pick_menu_item(&mut rt, "paste");
    right_click_key(&mut rt, "chat-composer-text");
    pick_menu_item(&mut rt, "send-message");
    assert_eq!(rt.state.chat.composer, "");
    assert_eq!(rt.state.chat_messages.len(), 1);
}

#[test]
fn chat_composer_context_menu_pastes_clipboard_image() {
    let mut rt = rt_with_server();
    let board = rune::clipboard::memory();
    let image = rune::ClipboardImage::from_png(TINY_PNG.to_vec()).expect("valid png");
    board.set_content(rune::ClipboardContent::default().with_image(image));
    rt.use_clipboard(&board);

    right_click_key(&mut rt, "chat-composer-text");
    pick_menu_item(&mut rt, "paste");
    assert!(
        rt.state
            .take_pending_commands()
            .iter()
            .any(|cmd| matches!(cmd, emumble_core::BackendCommand::SendTextMessage { .. }))
    );
}

#[test]
fn settings_search_context_menu_pastes_and_escape_closes_only_menu() {
    let mut rt = rt_with_server();
    let board = rune::clipboard::memory();
    board.set_text("density");
    rt.use_clipboard(&board);

    open_settings(&mut rt);
    right_click_key(&mut rt, "settings-search-input");
    assert!(rt.state.popup_menu.is_some());
    rt.key(KeyEvent::from(Key::Escape));
    rt.frame(DT);
    assert!(rt.state.popup_menu.is_none());
    assert!(rt.state.settings_panel.open);

    right_click_key(&mut rt, "settings-search-input");
    pick_menu_item(&mut rt, "paste");
    assert_eq!(rt.state.settings_panel.search.text(), "density");
    assert!(rt.state.settings_panel.open);
}

#[test]
fn bookmark_and_secure_stream_password_fields_respect_field_menu_rules() {
    let mut rt = rt_with_server();
    let board = rune::clipboard::memory();
    board.set_text("voice.example.org");
    rt.use_clipboard(&board);

    rt.update(|state, _| {
        assert!(state.dispatch(UiAction::OpenBookmarks));
    });
    rt.frame(DT);
    right_click_key(&mut rt, "quick-connect-host");
    pick_menu_item(&mut rt, "paste");
    assert_eq!(rt.state.quick_connect.host, "voice.example.org");

    rt.update(|state, _| {
        assert!(state.dispatch(UiAction::OpenBookmarkEditor(None)));
    });
    rt.frame(DT);
    right_click_key(&mut rt, "bookmark-editor-host");
    pick_menu_item(&mut rt, "paste");
    assert_eq!(
        rt.state.bookmark_editor.as_ref().unwrap().host,
        "voice.example.org"
    );
    right_click_key(&mut rt, "bookmark-editor-host");
    pick_menu_item(&mut rt, "clear");
    assert_eq!(rt.state.bookmark_editor.as_ref().unwrap().host, "");

    rt.update(|state, _| {
        state.close_all_modals();
        state.settings.ui.show_advanced_screen_share = true;
        state.vdo_channel_streams.insert(
            4,
            vec![VdoChannelStreamDto {
                stream_id: "locked-1".to_owned(),
                channel_id: 4,
                publisher_session: Some(2),
                publisher_name: Some("bob".to_owned()),
                label: "Locked".to_owned(),
                quality_summary: "720p30".to_owned(),
                has_audio: false,
                password_protected: true,
                unlocked: false,
                subscribed: false,
                local_owned: false,
                invite_url: "https://vdo.ninja/?view=locked-1".to_owned(),
                audio_gain_millis: 1_000,
                audio_muted: false,
            }],
        );
    });
    rt.frame(DT);
    board.set_text("secret-pw");
    right_click_key(&mut rt, "stream-card-password-field-locked-1");
    let keys = element_keys(&rt);
    assert!(!keys.contains("popup-menu-item-undo"));
    assert!(keys.contains("popup-menu-item-paste"));
    pick_menu_item(&mut rt, "paste");
    assert_eq!(
        rt.state
            .chat
            .password_drafts
            .get("locked-1")
            .map(String::as_str),
        Some("secret-pw")
    );
    right_click_key(&mut rt, "stream-card-password-field-locked-1");
    pick_menu_item(&mut rt, "select-all");
    right_click_key(&mut rt, "stream-card-password-field-locked-1");
    let cut_disabled = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("popup-menu-item-cut"))
        .expect("cut entry");
    assert!(cut_disabled.disabled);
    pick_menu_item(&mut rt, "clear");
    assert_eq!(
        rt.state
            .chat
            .password_drafts
            .get("locked-1")
            .map(String::as_str),
        Some("")
    );
}

#[test]
fn channel_kick_ban_and_color_scheme_fields_sync_and_keyboard_opens_field_menu() {
    let mut rt = rt_with_server();
    let board = rune::clipboard::memory();
    board.set_text("Lounge");
    rt.use_clipboard(&board);

    rt.update(|state, _| {
        assert!(state.dispatch(UiAction::OpenChannelEditorIn(0)));
    });
    rt.frame(DT);
    click_key(&mut rt, "channel-editor-name");
    rt.key(KeyEvent::from(Key::ContextMenu));
    rt.frame(DT);
    pick_menu_item(&mut rt, "paste");
    assert_eq!(
        rt.state.moderation.channel_editor.as_ref().unwrap().name,
        "Lounge"
    );

    rt.update(|state, _| {
        state.close_all_modals();
        assert!(state.dispatch(UiAction::OpenKickBanDialog {
            session: 2,
            ban: true,
        }));
    });
    rt.frame(DT);
    click_key(&mut rt, "kickban-reason");
    rt.key(KeyEvent {
        key: Key::Function(10),
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    });
    rt.frame(DT);
    pick_menu_item(&mut rt, "paste");
    assert_eq!(
        rt.state.moderation.kick_ban.as_ref().unwrap().reason,
        "Lounge"
    );

    rt.update(|state, _| {
        state.close_all_modals();
        assert!(state.dispatch(UiAction::OpenSettingsTab(
            emumble_app::state::SettingsTab::Appearance
        )));
        assert!(state.dispatch(UiAction::OpenNewColorSchemeEditor));
    });
    rt.frame(DT);
    super::helpers::scroll_settings_to_key(&mut rt, "color-scheme-editor-name");
    board.set_text("Sunset");
    right_click_key(&mut rt, "color-scheme-editor-name");
    pick_menu_item(&mut rt, "clear");
    right_click_key(&mut rt, "color-scheme-editor-name");
    pick_menu_item(&mut rt, "paste");
    assert_eq!(
        rt.state.color_scheme_editor.as_ref().unwrap().name,
        "Sunset"
    );
}
