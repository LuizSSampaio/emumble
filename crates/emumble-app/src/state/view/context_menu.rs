//! Right-click context menus for users and channels with Mumble ACL permission gating.

use super::super::theme;
use emumble_core::permissions::{
    BAN, KICK, MAKE_CHANNEL, MOVE, MUTE_DEAFEN, REGISTER, has_permission,
};
use rune::tok;
use rune::{El, row};

use super::super::{AppState, ContextTarget, UiAction};
use super::widgets::{button, card, line};

pub(super) fn render(s: &AppState) -> Option<El> {
    let menu = s.context_menu?;
    let mut children = Vec::new();
    match menu.target {
        ContextTarget::User(session) => render_user_menu(s, session, &mut children),
        ContextTarget::Channel(channel_id) => render_channel_menu(s, channel_id, &mut children),
    }
    children.push(button(
        "context-menu-close",
        "Close Menu",
        UiAction::CloseContextMenu,
    ));
    Some(card("context-menu", "Context Menu", children))
}

fn render_user_menu(s: &AppState, session: u32, children: &mut Vec<El>) {
    let Some(user) = s.users.get(&session) else {
        children.push(line(
            "context-menu-missing-user",
            "User no longer present.",
            true,
        ));
        return;
    };
    let name = user.name.clone();
    let channel_id = user.channel_id;
    let sharing_stream = s
        .vdo_channel_streams
        .values()
        .flatten()
        .find(|stream| {
            stream.publisher_session == Some(session)
                || stream.publisher_name.as_deref() == Some(name.as_str())
        })
        .map(|stream| stream.stream_id.clone());

    children.push(line(
        "context-user-name",
        format!("User: {name} (session {session})"),
        false,
    ));
    if let Some(stream_id) = sharing_stream {
        let watched = s.chat.watched_streams.contains(&stream_id);
        children.push(button(
            "context-watch-screen-share",
            if watched {
                "Stop Screen Share"
            } else {
                "Watch Screen Share"
            },
            if watched {
                UiAction::StopWatchingStream(stream_id)
            } else {
                UiAction::WatchStream {
                    stream_id,
                    password: None,
                }
            },
        ));
    }

    let local = s
        .local_user_controls
        .get(&session)
        .copied()
        .unwrap_or_default();
    children.push(line(
        "context-local-volume",
        format!(
            "Local Volume: {}% (0%-200%)",
            u32::from(local.gain_millis) / 10
        ),
        true,
    ));
    children.push(
        row()
            .gap(theme::current_space(tok::space::S1))
            .child(button(
                "context-volume-down",
                "-",
                UiAction::SetLocalUserVolume {
                    session,
                    gain_millis: local.gain_millis.saturating_sub(100),
                },
            ))
            .child(button(
                "context-volume-up",
                "+",
                UiAction::SetLocalUserVolume {
                    session,
                    gain_millis: local.gain_millis.saturating_add(100).min(2000),
                },
            )),
    );
    children.push(button(
        "context-local-mute",
        if local.muted {
            "Unmute Locally"
        } else {
            "Mute Locally"
        },
        UiAction::ToggleLocalUserMuted(session),
    ));
    children.push(button(
        "context-private-message",
        "Send Private Message",
        UiAction::OpenPrivateChat(session),
    ));
    children.push(button(
        "context-user-info",
        "User Information / Stats",
        UiAction::RequestUserStats {
            session,
            stats_only: true,
        },
    ));

    let mask = s.channel_permissions(channel_id);
    if has_permission(mask, MUTE_DEAFEN) {
        children.push(button(
            "context-server-mute",
            "Server Mute",
            UiAction::AdminSetMute {
                session,
                muted: !user.mute,
            },
        ));
        children.push(button(
            "context-server-deafen",
            "Server Deafen",
            UiAction::AdminSetDeaf {
                session,
                deaf: !user.deaf,
            },
        ));
        children.push(button(
            "context-suppress",
            if user.suppress {
                "Unsuppress"
            } else {
                "Suppress"
            },
            UiAction::AdminSetSuppress {
                session,
                suppressed: !user.suppress,
            },
        ));
        children.push(button(
            "context-priority-speaker",
            "Priority Speaker",
            UiAction::AdminSetPrioritySpeaker {
                session,
                enabled: !user.priority_speaker,
            },
        ));
    }
    if has_permission(mask, MOVE) {
        children.push(button(
            "context-move-to-channel",
            "Move to Channel",
            UiAction::AdminMoveToChannel {
                session,
                channel_id: s.current_channel_id().unwrap_or(channel_id),
            },
        ));
    }
    if has_permission(mask, KICK) {
        children.push(button(
            "context-kick",
            "Kick",
            UiAction::OpenKickBanDialog {
                session,
                ban: false,
            },
        ));
    }
    if has_permission(mask, BAN) {
        children.push(button(
            "context-ban",
            "Ban",
            UiAction::OpenKickBanDialog { session, ban: true },
        ));
    }
    if has_permission(mask, REGISTER) {
        children.push(button(
            "context-register-user",
            "Register User",
            UiAction::AdminRegisterUser { session },
        ));
    }
}

fn render_channel_menu(s: &AppState, channel_id: u32, children: &mut Vec<El>) {
    let name = s
        .channels
        .get(&channel_id)
        .map(|ch| ch.name.clone())
        .unwrap_or_else(|| format!("channel {channel_id}"));
    children.push(line(
        "context-channel-name",
        format!("Channel: {name}"),
        false,
    ));
    children.push(button(
        "context-join-channel",
        "Join Channel",
        UiAction::JoinChannel(channel_id),
    ));
    children.push(button(
        "context-send-channel-message",
        "Send Message to Channel / Subtree",
        UiAction::SwitchChatTab(super::super::ChatTab::Channel(channel_id)),
    ));
    let mask = s.channel_permissions(channel_id);
    if has_permission(mask, MAKE_CHANNEL) {
        children.push(button(
            "context-create-subchannel",
            "Create Subchannel",
            UiAction::OpenChannelEditor(None),
        ));
        children.push(button(
            "context-edit-channel",
            "Edit Channel",
            UiAction::OpenChannelEditor(Some(channel_id)),
        ));
        children.push(button(
            "context-remove-channel",
            "Remove Channel",
            UiAction::RemoveChannel(channel_id),
        ));
    }
}
