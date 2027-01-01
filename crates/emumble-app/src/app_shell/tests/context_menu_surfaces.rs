//! Headless tests for shell chrome, notifications, bookmarks, security, settings, and layout context menus.

use emumble_app::state::{
    AppState, ContextTarget, LayoutAction, PendingTofuChallenge, SettingsTab, SummaryCardKind,
    UiAction,
};
use emumble_core::{
    AppEvent, ClientIdentitySummary, IdentityFormatDto, MumbleBanEntry, NoticeLevel,
    ServerBookmark, ServerEndpointKey, TrustedServerCertSummary,
};
use rune::Runtime;

use super::chat_support::snapshot;
use super::helpers::{click_key, element_keys, shell_runtime};

const DT: f64 = 1.0 / 60.0;

fn rt_ready() -> Runtime<AppState> {
    let mut rt = shell_runtime(AppState::default());
    rt.update(|state, _| {
        assert!(state.apply_event(AppEvent::ServerSynced(snapshot(1, 4, Some(500), None))));
    });
    rt.frame(0.0);
    rt
}

fn open(rt: &mut Runtime<AppState>, target: ContextTarget) {
    rt.update(|state, _| {
        assert!(state.dispatch(UiAction::OpenContextMenu(target)));
    });
    rt.frame(DT);
}

#[test]
fn server_status_and_bottom_status_bar_context_menus_work() {
    let mut rt = rt_ready();
    let board = rune::clipboard::memory();
    rt.use_clipboard(&board);

    open(&mut rt, ContextTarget::ServerStatus);
    click_key(&mut rt, "context-server-copy-status");
    rt.frame(DT);
    assert!(board.text().as_deref().is_some_and(|t| t.contains("Lobby")));

    open(&mut rt, ContextTarget::StatusBar);
    click_key(&mut rt, "context-status-mute");
    rt.frame(DT);
    assert!(rt.state.self_muted);

    open(&mut rt, ContextTarget::StatusBar);
    click_key(&mut rt, "context-status-audio-settings");
    rt.frame(DT);
    assert!(rt.state.settings_panel.open);
    assert_eq!(rt.state.settings_panel.tab, SettingsTab::VoiceAudio);
}

#[test]
fn notification_and_toast_context_menus_copy_dismiss_and_clear() {
    let mut rt = rt_ready();
    let board = rune::clipboard::memory();
    rt.use_clipboard(&board);
    rt.update(|state, _| {
        state.push_notification(NoticeLevel::Warning, "Disk almost full".to_owned());
    });
    rt.frame(DT);

    open(&mut rt, ContextTarget::Notification(0));
    click_key(&mut rt, "context-notification-copy");
    rt.frame(DT);
    assert_eq!(
        board.text().as_deref().map(String::as_str),
        Some("Disk almost full")
    );

    let toast_id = rt.state.notification_center.toasts[0].id;
    open(&mut rt, ContextTarget::Toast(toast_id));
    click_key(&mut rt, "context-toast-dismiss");
    rt.frame(DT);
    assert!(rt.state.notification_center.toasts.is_empty());

    open(&mut rt, ContextTarget::Notification(0));
    click_key(&mut rt, "context-notification-dismiss");
    rt.frame(DT);
    assert!(rt.state.notifications.is_empty());
}

#[test]
fn bookmark_and_credential_context_menus_copy_and_edit() {
    let mut rt = rt_ready();
    let board = rune::clipboard::memory();
    rt.use_clipboard(&board);
    let id = emumble_core::ServerId::new("bm-1").unwrap();
    rt.update(|state, _| {
        state.bookmarks.push(ServerBookmark {
            id: id.clone(),
            label: "Home".to_owned(),
            host: "voice.home".to_owned(),
            port: 64738,
            username: "alice".to_owned(),
            password: None,
            saved_credentials: Vec::new(),
            access_tokens: Vec::new(),
            identity_id: None,
            auto_connect: false,
            last_channel: None,
        });
    });
    rt.frame(DT);

    open(&mut rt, ContextTarget::Bookmark(id.clone()));
    click_key(&mut rt, "context-bookmark-copy-address");
    rt.frame(DT);
    assert_eq!(
        board.text().as_deref().map(String::as_str),
        Some("voice.home:64738")
    );

    open(
        &mut rt,
        ContextTarget::BookmarkCredential {
            id: id.clone(),
            index: 0,
        },
    );
    click_key(&mut rt, "context-credential-copy-username");
    rt.frame(DT);
    assert_eq!(board.text().as_deref().map(String::as_str), Some("alice"));

    open(&mut rt, ContextTarget::Bookmark(id));
    click_key(&mut rt, "context-bookmark-edit");
    rt.frame(DT);
    assert!(rt.state.bookmark_editor.is_some());
}

#[test]
fn tofu_identity_and_ban_list_context_menus_copy_and_act() {
    let mut rt = rt_ready();
    let board = rune::clipboard::memory();
    rt.use_clipboard(&board);
    let identity_id = emumble_core::IdentityId::new("id-1").unwrap();
    rt.update(|state, _| {
        state.pending_tofu = Some(PendingTofuChallenge {
            endpoint: ServerEndpointKey::new("mumble.test", 64738).unwrap(),
            cert: TrustedServerCertSummary {
                sha256_hex: "deadbeef".to_owned(),
                sha1_hex: None,
                subject: Some("CN=test".to_owned()),
                issuer: None,
                valid_from: None,
                valid_until: None,
            },
            previous_sha256: None,
        });
        state.client_identities.push(ClientIdentitySummary {
            id: identity_id.clone(),
            label: "Main".to_owned(),
            common_name: Some("alice".to_owned()),
            sha1_hex: "112233".to_owned(),
            sha256_hex: "aabbcc".to_owned(),
            format: IdentityFormatDto::Pkcs12,
            has_passphrase: false,
        });
        state.moderation.ban_list_draft.push(MumbleBanEntry {
            address_cidr: "192.0.2.0".to_owned(),
            mask_bits: 24,
            name: Some("spam".to_owned()),
            hash: Some("cafebabe".to_owned()),
            reason: Some("flood".to_owned()),
            start: None,
            duration_secs: None,
        });
    });
    rt.frame(DT);

    open(&mut rt, ContextTarget::TofuCert);
    click_key(&mut rt, "context-tofu-copy-sha256");
    rt.frame(DT);
    assert_eq!(
        board.text().as_deref().map(String::as_str),
        Some("deadbeef")
    );

    open(&mut rt, ContextTarget::Identity(identity_id));
    click_key(&mut rt, "context-identity-copy-sha1");
    rt.frame(DT);
    assert_eq!(board.text().as_deref().map(String::as_str), Some("112233"));

    open(&mut rt, ContextTarget::BanEntry(0));
    click_key(&mut rt, "context-ban-copy-hash");
    rt.frame(DT);
    assert_eq!(
        board.text().as_deref().map(String::as_str),
        Some("cafebabe")
    );

    open(&mut rt, ContextTarget::BanEntry(0));
    click_key(&mut rt, "context-ban-remove");
    rt.frame(DT);
    assert!(rt.state.moderation.ban_list_draft.is_empty());
}

#[test]
fn about_color_scheme_layout_tab_and_summary_card_context_menus_work() {
    let mut rt = rt_ready();
    let board = rune::clipboard::memory();
    rt.use_clipboard(&board);

    open(
        &mut rt,
        ContextTarget::CopyableValue {
            label: "Logs directory".to_owned(),
            value: "/tmp/emumble-logs".to_owned(),
        },
    );
    click_key(&mut rt, "context-value-copy");
    rt.frame(DT);
    assert_eq!(
        board.text().as_deref().map(String::as_str),
        Some("/tmp/emumble-logs")
    );

    open(
        &mut rt,
        ContextTarget::ExternalLink {
            label: "GitHub".to_owned(),
            url: "https://github.com/LuizSSampaio/emumble".to_owned(),
        },
    );
    click_key(&mut rt, "context-link-open");
    rt.frame(DT);
    assert_eq!(
        rt.take_url_requests(),
        vec!["https://github.com/LuizSSampaio/emumble".to_owned()]
    );

    open(
        &mut rt,
        ContextTarget::ColorScheme {
            id: "nord".to_owned(),
            builtin: true,
        },
    );
    assert!(!element_keys(&rt).contains("context-scheme-delete"));
    click_key(&mut rt, "context-scheme-select");
    rt.frame(DT);
    assert_eq!(
        rt.state.settings_panel.draft.ui.color_scheme.as_deref(),
        Some("nord")
    );

    rt.update(|state, _| {
        assert!(state.dispatch(UiAction::Layout(LayoutAction::SetSplitKind {
            split_id: emumble_app::state::LAYOUT_ROOT_ID.to_owned(),
            kind: emumble_app::state::SplitKind::Tabs,
        })));
    });
    rt.frame(DT);
    open(
        &mut rt,
        ContextTarget::LayoutTab {
            split_id: emumble_app::state::LAYOUT_ROOT_ID.to_owned(),
            index: 1,
            panel_id: "chat-panel".to_owned(),
        },
    );
    click_key(&mut rt, "context-layout-tab-select");
    rt.frame(DT);

    open(&mut rt, ContextTarget::SummaryCard(SummaryCardKind::Audio));
    click_key(&mut rt, "context-summary-copy");
    rt.frame(DT);
    assert!(board.text().as_deref().is_some_and(|t| t.contains("Mic")));
}
