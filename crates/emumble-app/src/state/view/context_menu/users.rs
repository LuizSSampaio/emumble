//! User context menu actions with permission gating.

use super::super::super::theme;
use emumble_core::permissions::{BAN, KICK, MOVE, MUTE_DEAFEN, REGISTER, has_permission};
use rune::row;
use rune::tok;

use super::super::super::{AppState, UiAction};
use super::super::icons;
use super::super::widgets::icon_action;
use super::{ContextMenuEntry, FloatingContextMenu};

pub(super) fn populate_menu(s: &AppState, session: u32, menu: &mut FloatingContextMenu) {
    let blue = theme::current_accent(0);
    let green = theme::current_accent(4);
    let red = theme::current_accent(2);
    let Some(user) = s.users.get(&session) else {
        menu.push(ContextMenuEntry::secondary(
            "context-menu-missing-user",
            "User no longer present.",
        ));
        return;
    };
    let name = user.name.clone();
    let channel_id = user.channel_id;
    let sharing_stream = s
        .vdo_channel_streams
        .get(&channel_id)
        .into_iter()
        .flatten()
        .find(|stream| stream.publisher_session == Some(session))
        .or_else(|| {
            s.vdo_channel_streams
                .get(&channel_id)
                .into_iter()
                .flatten()
                .find(|stream| {
                    stream.publisher_session.is_none()
                        && stream.publisher_name.as_deref() == Some(name.as_str())
                })
        })
        .map(|stream| (stream.stream_id.clone(), stream.local_owned));

    menu.push(ContextMenuEntry::header(
        "context-user-name",
        format!("User: {name} (session {session})"),
    ));
    if let Some((stream_id, local_owned)) = sharing_stream {
        if local_owned {
            menu.push(ContextMenuEntry::action(
                "context-watch-screen-share",
                "Stop Sharing Screen",
                &icons::CLOSE,
                red,
                UiAction::StopSharing,
            ));
        } else {
            let watched = s.chat.watched_streams.contains(&stream_id);
            menu.push(ContextMenuEntry::action(
                "context-watch-screen-share",
                if watched {
                    "Stop Watching Screen Share"
                } else {
                    "Watch Screen Share"
                },
                if watched {
                    &icons::CLOSE
                } else {
                    &icons::SCREEN_SHARE
                },
                if watched { red } else { green },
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
    }

    let local = s
        .local_user_controls
        .get(&session)
        .copied()
        .unwrap_or_default();
    menu.push(ContextMenuEntry::secondary(
        "context-local-volume",
        format!(
            "Local Volume: {}% (0%-200%)",
            u32::from(local.gain_millis) / 10
        ),
    ));
    menu.push(ContextMenuEntry::custom(
        row()
            .gap(theme::current_space(tok::space::S1))
            .child(icon_action(
                "context-volume-down",
                "context-volume-down-icon",
                &icons::MINUS,
                blue,
                UiAction::SetLocalUserVolume {
                    session,
                    gain_millis: local.gain_millis.saturating_sub(100),
                },
            ))
            .child(icon_action(
                "context-volume-up",
                "context-volume-up-icon",
                &icons::PLUS,
                blue,
                UiAction::SetLocalUserVolume {
                    session,
                    gain_millis: local.gain_millis.saturating_add(100).min(2000),
                },
            )),
    ));
    menu.push(ContextMenuEntry::action(
        "context-local-mute",
        if local.muted {
            "Unmute Locally"
        } else {
            "Mute Locally"
        },
        if local.muted {
            &icons::VOLUME
        } else {
            &icons::VOLUME_OFF
        },
        if local.muted { green } else { red },
        UiAction::ToggleLocalUserMuted(session),
    ));
    menu.push(ContextMenuEntry::action(
        "context-private-message",
        "Send Private Message",
        &icons::CHAT,
        blue,
        UiAction::OpenPrivateChat(session),
    ));
    menu.push(ContextMenuEntry::action(
        "context-user-info",
        "User Information / Stats",
        &icons::INFO,
        blue,
        UiAction::RequestUserStats {
            session,
            stats_only: true,
        },
    ));

    let mask = s.channel_permissions(channel_id);
    if has_permission(mask, MUTE_DEAFEN) {
        menu.push(ContextMenuEntry::action(
            "context-server-mute",
            "Server Mute",
            if user.mute {
                &icons::MIC
            } else {
                &icons::MIC_OFF
            },
            if user.mute { green } else { red },
            UiAction::AdminSetMute {
                session,
                muted: !user.mute,
            },
        ));
        menu.push(ContextMenuEntry::action(
            "context-server-deafen",
            "Server Deafen",
            if user.deaf {
                &icons::HEADPHONES
            } else {
                &icons::HEADPHONES_OFF
            },
            if user.deaf { green } else { red },
            UiAction::AdminSetDeaf {
                session,
                deaf: !user.deaf,
            },
        ));
        menu.push(ContextMenuEntry::action(
            "context-suppress",
            if user.suppress {
                "Unsuppress"
            } else {
                "Suppress"
            },
            &icons::VOLUME_OFF,
            red,
            UiAction::AdminSetSuppress {
                session,
                suppressed: !user.suppress,
            },
        ));
        menu.push(ContextMenuEntry::action(
            "context-priority-speaker",
            "Priority Speaker",
            &icons::STAR,
            theme::current_accent(3),
            UiAction::AdminSetPrioritySpeaker {
                session,
                enabled: !user.priority_speaker,
            },
        ));
    }
    if has_permission(mask, MOVE) {
        menu.push(ContextMenuEntry::action(
            "context-move-to-channel",
            "Move to Channel",
            &icons::ARROW_RIGHT,
            blue,
            UiAction::OpenMoveUserDialog { session },
        ));
    }
    if has_permission(mask, KICK) {
        menu.push(ContextMenuEntry::action(
            "context-kick",
            "Kick",
            &icons::EXIT,
            red,
            UiAction::OpenKickBanDialog {
                session,
                ban: false,
            },
        ));
    }
    if has_permission(mask, BAN) {
        menu.push(ContextMenuEntry::action(
            "context-ban",
            "Ban",
            &icons::BAN,
            red,
            UiAction::OpenKickBanDialog { session, ban: true },
        ));
    }
    if has_permission(mask, REGISTER) {
        menu.push(ContextMenuEntry::action(
            "context-register-user",
            "Register User",
            &icons::CERTIFICATE,
            green,
            UiAction::AdminRegisterUser { session },
        ));
    }
}
