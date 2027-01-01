//! Permission-gated Mumble administration entries for the user context menu.

use emumble_core::MumbleUser;
use emumble_core::permissions::{BAN, KICK, MOVE, MUTE_DEAFEN, REGISTER, has_permission};

use super::super::super::super::{AppState, UiAction, theme};
use super::super::super::icons;
use super::super::{ContextMenuEntry, FloatingContextMenu};

pub(super) fn populate_admin_entries(
    s: &AppState,
    session: u32,
    user: &MumbleUser,
    menu: &mut FloatingContextMenu,
) {
    let blue = theme::current_accent(0);
    let green = theme::current_accent(4);
    let red = theme::current_accent(2);
    let mask = s.channel_permissions(user.channel_id);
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
