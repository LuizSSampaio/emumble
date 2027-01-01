//! Top action bar with connection status, self mute/deafen, share, and settings controls.

use super::super::theme;
use rune::tok::{self, type_};
use rune::{El, row, text};

use super::super::{AppState, UiAction};
use super::icons;
use super::widgets::{badge, icon_hover_button, primary_icon_button};

pub(super) fn render(s: &AppState) -> El {
    let t = theme::current_theme();
    let channel_label = s
        .current_channel_id()
        .and_then(|id| s.channels.get(&id))
        .map(|ch| ch.name.as_str())
        .unwrap_or("No channel");
    let status = format!("{} · {}", s.server_connection_label(), channel_label);
    let mute_glyph = if s.self_muted {
        &icons::MIC_OFF
    } else {
        &icons::MIC
    };
    let mute_color = if s.self_muted {
        theme::current_accent(2)
    } else {
        theme::current_accent(4)
    };
    let deafen_glyph = if s.self_deafened {
        &icons::HEADPHONES_OFF
    } else {
        &icons::HEADPHONES
    };
    let deafen_color = if s.self_deafened {
        theme::current_accent(2)
    } else {
        theme::current_accent(4)
    };

    let mut actions = row()
        .min_w(0.0)
        .gap(theme::current_space(tok::space::S1))
        .items_center()
        .child(icon_hover_button(
            "self-mute-button",
            "self-mute-icon",
            if s.self_muted { "Unmute" } else { "Self Mute" },
            mute_glyph,
            mute_color,
            UiAction::ToggleSelfMute,
        ))
        .child(icon_hover_button(
            "self-deafen-button",
            "self-deafen-icon",
            if s.self_deafened {
                "Undeafen"
            } else {
                "Self Deafen"
            },
            deafen_glyph,
            deafen_color,
            UiAction::ToggleSelfDeaf,
        ))
        .child(if s.has_active_local_share() {
            icon_hover_button(
                "share-screen-button",
                "share-screen-icon",
                "Stop Sharing",
                &icons::CLOSE,
                theme::current_accent(2),
                UiAction::StopSharing,
            )
        } else {
            icon_hover_button(
                "share-screen-button",
                "share-screen-icon",
                "Share Screen",
                &icons::SCREEN_SHARE,
                theme::current_accent(4),
                UiAction::BeginScreenShare,
            )
        });
    if s.is_connected() {
        actions = actions.child(icon_hover_button(
            "disconnect-button",
            "disconnect-icon",
            "Disconnect",
            &icons::DISCONNECT,
            theme::current_accent(2),
            UiAction::Disconnect,
        ));
    }
    actions = actions.child(icon_hover_button(
        "settings-button",
        "settings-button-icon",
        "Settings",
        &icons::COG,
        t.text_secondary,
        UiAction::OpenSettings,
    ));

    row()
        .key("top-action-bar")
        .w_full()
        .min_w(0.0)
        .gap(theme::current_space(tok::space::S2))
        .items_center()
        .justify_between()
        .padding(theme::current_space(tok::space::S2))
        .radius(tok::radius::MD)
        .clip_rounded(tok::radius::MD)
        .fill(t.card)
        .border(1.0, t.card_border)
        .child(
            row()
                .min_w(0.0)
                .gap(theme::current_space(tok::space::S2))
                .items_center()
                .child(
                    text("emumble")
                        .key("app-title")
                        .font(type_::TITLE)
                        .color(t.text)
                        .shrink_by(0.0),
                )
                .child(
                    primary_icon_button(
                        "connect-bookmarks-button",
                        "connect-bookmarks-icon",
                        "Connect",
                        &icons::CONNECT,
                        UiAction::OpenBookmarks,
                    )
                    .help("Connect to a server or manage saved bookmarks"),
                )
                .child(super::context_menu::attach(
                    badge(
                        "server-channel-status",
                        status,
                        if s.is_connected() {
                            theme::current_accent(4)
                        } else {
                            t.text_secondary
                        },
                        t.control_track,
                    ),
                    super::super::ContextTarget::ServerStatus,
                )),
        )
        .child(actions)
}
