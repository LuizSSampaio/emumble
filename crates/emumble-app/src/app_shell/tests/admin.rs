use emumble_app::state::{AppState, ContextTarget, UiAction};
use emumble_core::permissions::{BAN, MAKE_CHANNEL, MOVE, MUTE_DEAFEN, WRITE};
use emumble_core::{AppEvent, BackendCommand};
use rune::{Key, KeyEvent, Runtime};

use super::chat_support::{snapshot, user};
use super::helpers::{click_key, element_keys, shell_runtime};

const DT: f64 = 1.0 / 60.0;

fn admin_rt(perms: u32) -> Runtime<AppState> {
    let mut rt = shell_runtime(AppState::default());
    rt.update(|state, _| {
        let mut snap = snapshot(1, 4, Some(500), None);
        snap.users.push(user(2, "bob", 4));
        snap.permissions = vec![(0, perms), (4, perms)];
        assert!(state.apply_event(AppEvent::ServerSynced(snap)));
    });
    rt.frame(0.0);
    rt
}

fn type_text(rt: &mut Runtime<AppState>, text: &str) {
    for ch in text.chars() {
        rt.key(KeyEvent::from(Key::Text(ch.to_string())));
        rt.frame(DT);
    }
}

fn text_rect(rt: &Runtime<AppState>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"))
        .rect
}

#[test]
fn create_channel_button_is_gone_and_lives_in_channel_tree_context_menu() {
    let rt = admin_rt(MAKE_CHANNEL);
    let keys = element_keys(&rt);
    assert!(!keys.contains("channel-create-button"));
    assert!(!keys.contains("channel-create-button-icon"));

    let header = text_rect(&rt, "channel-tree-header");
    let x = header[0] + header[2] * 0.5;
    let y = header[1] + header[3] * 0.5;
    let mut rt = rt;
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.0);
    assert_eq!(
        rt.state.context_menu.as_ref().expect("tree menu").target,
        ContextTarget::ChannelTree
    );
    let keys = element_keys(&rt);
    assert!(keys.contains("context-create-channel"));
}

#[test]
fn channel_context_menu_gates_admin_actions_by_permissions() {
    let mut rt = admin_rt(MAKE_CHANNEL | WRITE);
    rt.update(|state, _| {
        assert!(state.dispatch(UiAction::OpenContextMenu(ContextTarget::Channel(4))));
    });
    rt.frame(0.0);
    let keys = element_keys(&rt);
    assert!(keys.contains("context-create-channel"));
    assert!(keys.contains("context-edit-channel"));
    assert!(keys.contains("context-remove-channel"));
    assert!(!keys.contains("context-ban-list"));

    let mut rt = admin_rt(MAKE_CHANNEL);
    rt.update(|state, _| {
        assert!(state.dispatch(UiAction::OpenContextMenu(ContextTarget::Channel(4))));
    });
    rt.frame(0.0);
    let keys = element_keys(&rt);
    assert!(keys.contains("context-create-channel"));
    assert!(!keys.contains("context-edit-channel"));
    assert!(keys.contains("context-remove-channel"));

    let mut rt = admin_rt(0);
    rt.update(|state, _| {
        assert!(state.dispatch(UiAction::OpenContextMenu(ContextTarget::Channel(4))));
    });
    rt.frame(0.0);
    let keys = element_keys(&rt);
    assert!(!keys.contains("context-create-channel"));
    assert!(!keys.contains("context-edit-channel"));
    assert!(!keys.contains("context-remove-channel"));
}

#[test]
fn creating_a_subchannel_uses_clicked_channel_as_parent_and_typed_fields() {
    let mut rt = admin_rt(MAKE_CHANNEL);
    rt.update(|state, _| {
        assert!(state.dispatch(UiAction::OpenContextMenu(ContextTarget::Channel(4))));
    });
    rt.frame(0.0);
    click_key(&mut rt, "context-create-channel");
    assert!(rt.state.moderation.channel_editor.is_some());
    assert_eq!(
        rt.state
            .moderation
            .channel_editor
            .as_ref()
            .unwrap()
            .parent_id,
        4
    );
    rt.frame(0.0);
    rt.click("channel-editor-name");
    rt.frame(DT);
    type_text(&mut rt, "Gaming");
    click_key(&mut rt, "channel-editor-save");
    let commands = rt.state.take_pending_commands();
    assert!(matches!(
        commands.as_slice(),
        [BackendCommand::CreateChannel(spec)]
            if spec.parent_id == 4 && spec.name == "Gaming"
    ));
}

#[test]
fn editing_and_removing_channels_are_gated_and_command_the_backend() {
    let mut rt = admin_rt(MAKE_CHANNEL | WRITE);
    rt.update(|state, _| {
        assert!(state.dispatch(UiAction::OpenContextMenu(ContextTarget::Channel(4))));
    });
    rt.frame(0.0);
    click_key(&mut rt, "context-edit-channel");
    assert!(rt.state.moderation.channel_editor.is_some());
    rt.frame(0.0);
    rt.click("channel-editor-description");
    rt.frame(DT);
    type_text(&mut rt, "Welcome");
    click_key(&mut rt, "channel-editor-save");
    let commands = rt.state.take_pending_commands();
    assert!(matches!(
        commands.as_slice(),
        [BackendCommand::EditChannel(spec)]
            if spec.channel_id == 4 && spec.description.as_deref() == Some("Welcome")
    ));

    rt.update(|state, _| {
        assert!(state.dispatch(UiAction::OpenContextMenu(ContextTarget::Channel(4))));
    });
    rt.frame(0.0);
    click_key(&mut rt, "context-remove-channel");
    let commands = rt.state.take_pending_commands();
    assert!(matches!(
        commands.as_slice(),
        [BackendCommand::RemoveChannel { channel_id: 4 }]
    ));
}

#[test]
fn user_admin_actions_are_gated_and_move_picker_selects_target_channel() {
    let mut rt = admin_rt(MUTE_DEAFEN | MOVE);
    rt.update(|state, _| {
        assert!(state.dispatch(UiAction::OpenContextMenu(ContextTarget::User(2))));
    });
    rt.frame(0.0);
    let keys = element_keys(&rt);
    assert!(keys.contains("context-server-mute"));
    assert!(keys.contains("context-server-deafen"));
    assert!(keys.contains("context-move-to-channel"));
    assert!(!keys.contains("context-kick"));

    click_key(&mut rt, "context-server-mute");
    let commands = rt.state.take_pending_commands();
    assert!(matches!(
        commands.as_slice(),
        [BackendCommand::AdminUser {
            session: 2,
            action: emumble_core::AdminUserAction::SetMute(true)
        }]
    ));

    rt.update(|state, _| {
        assert!(state.dispatch(UiAction::OpenContextMenu(ContextTarget::User(2))));
    });
    rt.frame(0.0);
    click_key(&mut rt, "context-move-to-channel");
    assert!(rt.state.moderation.move_user.is_some());
    rt.frame(0.0);
    click_key(&mut rt, "move-user-channel-0");
    assert!(rt.state.moderation.move_user.is_none());
    let commands = rt.state.take_pending_commands();
    assert!(matches!(
        commands.as_slice(),
        [BackendCommand::AdminUser {
            session: 2,
            action: emumble_core::AdminUserAction::MoveToChannel(0)
        }]
    ));
}

#[test]
fn kick_ban_dialog_requires_reason_for_ban_and_sends_typed_reason() {
    let mut rt = admin_rt(emumble_core::permissions::KICK | BAN);
    rt.update(|state, _| {
        assert!(state.dispatch(UiAction::OpenKickBanDialog {
            session: 2,
            ban: true,
        }));
    });
    rt.frame(0.0);
    click_key(&mut rt, "kickban-submit");
    assert!(rt.state.moderation.kick_ban.is_some());
    rt.frame(0.0);
    rt.click("kickban-reason");
    rt.frame(DT);
    type_text(&mut rt, "flood");
    click_key(&mut rt, "kickban-submit");
    assert!(rt.state.moderation.kick_ban.is_none());
    let commands = rt.state.take_pending_commands();
    assert!(matches!(
        commands.as_slice(),
        [BackendCommand::BanUser { session: 2, reason: Some(reason) }] if reason == "flood"
    ));
}

#[test]
fn ban_list_opens_from_channel_tree_and_removes_entries() {
    let mut rt = admin_rt(BAN);
    rt.update(|state, _| {
        assert!(state.apply_event(AppEvent::BanListReceived(vec![
            emumble_core::MumbleBanEntry {
                address_cidr: "192.0.2.0".to_owned(),
                mask_bits: 24,
                name: None,
                hash: None,
                reason: Some("flood".to_owned()),
                start: None,
                duration_secs: None,
            },
        ])));
        assert!(state.dispatch(UiAction::OpenContextMenu(ContextTarget::ChannelTree)));
    });
    rt.frame(0.0);
    click_key(&mut rt, "context-ban-list");
    assert!(rt.state.moderation.ban_list_open);
    rt.frame(0.0);
    let keys = element_keys(&rt);
    assert!(keys.contains("ban-entry-0"));
    assert!(keys.contains("ban-entry-remove-0"));
    click_key(&mut rt, "ban-entry-remove-0");
    assert!(rt.state.moderation.ban_list_draft.is_empty());
    rt.frame(0.0);
    assert!(element_keys(&rt).contains("ban-list-empty"));
}

#[test]
fn editing_channel_validation_rejects_empty_name() {
    let mut rt = admin_rt(MAKE_CHANNEL);
    rt.update(|state, _| {
        assert!(state.dispatch(UiAction::OpenChannelEditorIn(0)));
        assert!(state.dispatch(UiAction::ToggleChannelEditorTemporary));
    });
    rt.frame(0.0);
    click_key(&mut rt, "channel-editor-save");
    assert!(rt.state.moderation.channel_editor.is_some());
    assert!(rt.state.pending_commands.is_empty());
}
