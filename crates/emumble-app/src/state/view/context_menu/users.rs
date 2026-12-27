//! User context menu actions with permission gating.

use super::super::super::theme;
use emumble_core::permissions::{BAN, KICK, MOVE, MUTE_DEAFEN, REGISTER, has_permission};
use rune::tok;
use rune::{El, row};

use super::super::super::{AppState, UiAction};
use super::super::icons;
use super::super::widgets::{icon_action, icon_button, line};
use super::push_action;

pub(super) fn render_user_menu(s: &AppState, session: u32, children: &mut Vec<El>) {
    let blue = theme::current_accent(0);
    let green = theme::current_accent(4);
    let red = theme::current_accent(2);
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
        children.push(icon_button(
            "context-watch-screen-share",
            "context-watch-screen-share-icon",
            if watched {
                "Stop Screen Share"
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
    );
    push_action(
        children,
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
    );
    push_action(
        children,
        "context-private-message",
        "Send Private Message",
        &icons::CHAT,
        blue,
        UiAction::OpenPrivateChat(session),
    );
    push_action(
        children,
        "context-user-info",
        "User Information / Stats",
        &icons::INFO,
        blue,
        UiAction::RequestUserStats {
            session,
            stats_only: true,
        },
    );

    let mask = s.channel_permissions(channel_id);
    if has_permission(mask, MUTE_DEAFEN) {
        push_action(
            children,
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
        );
        push_action(
            children,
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
        );
        push_action(
            children,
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
        );
        push_action(
            children,
            "context-priority-speaker",
            "Priority Speaker",
            &icons::STAR,
            theme::current_accent(3),
            UiAction::AdminSetPrioritySpeaker {
                session,
                enabled: !user.priority_speaker,
            },
        );
    }
    if has_permission(mask, MOVE) {
        push_action(
            children,
            "context-move-to-channel",
            "Move to Channel",
            &icons::ARROW_RIGHT,
            blue,
            UiAction::AdminMoveToChannel {
                session,
                channel_id: s.current_channel_id().unwrap_or(channel_id),
            },
        );
    }
    if has_permission(mask, KICK) {
        push_action(
            children,
            "context-kick",
            "Kick",
            &icons::EXIT,
            red,
            UiAction::OpenKickBanDialog {
                session,
                ban: false,
            },
        );
    }
    if has_permission(mask, BAN) {
        push_action(
            children,
            "context-ban",
            "Ban",
            &icons::BAN,
            red,
            UiAction::OpenKickBanDialog { session, ban: true },
        );
    }
    if has_permission(mask, REGISTER) {
        push_action(
            children,
            "context-register-user",
            "Register User",
            &icons::CERTIFICATE,
            green,
            UiAction::AdminRegisterUser { session },
        );
    }
}
