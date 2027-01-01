//! User context menu actions with permission gating.

use rune::{row, tok};

use super::super::super::{AppState, UiAction, theme};
use super::super::icons;
use super::super::widgets::icon_action_enabled;
use super::{ContextMenuEntry, FloatingContextMenu};

mod admin;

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
            .child(icon_action_enabled(
                "context-volume-down",
                "context-volume-down-icon",
                &icons::MINUS,
                blue,
                UiAction::SetLocalUserVolume {
                    session,
                    gain_millis: local.gain_millis.saturating_sub(100),
                },
                local.gain_millis > 0,
            ))
            .child(icon_action_enabled(
                "context-volume-up",
                "context-volume-up-icon",
                &icons::PLUS,
                blue,
                UiAction::SetLocalUserVolume {
                    session,
                    gain_millis: local.gain_millis.saturating_add(100).min(2000),
                },
                local.gain_millis < 2000,
            )),
    ));
    if local.gain_millis != 1_000 {
        menu.push(ContextMenuEntry::action(
            "context-volume-reset",
            "Reset Volume (100%)",
            &icons::REFRESH,
            blue,
            UiAction::SetLocalUserVolume {
                session,
                gain_millis: 1_000,
            },
        ));
    }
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
    menu.push(ContextMenuEntry::copy_text(
        "context-copy-username",
        "Copy Username",
        name,
    ));

    admin::populate_admin_entries(s, session, user, menu);
}
