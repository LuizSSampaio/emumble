//! Top action bar with connection status, self mute/deafen, share, and settings controls.

use super::super::theme;
use rune::tok::{self, type_};
use rune::{El, row, text};

use super::super::{AppState, UiAction};
use super::widgets::{badge, button};

pub(super) fn render(s: &AppState) -> El {
    let t = theme::current_theme();
    let channel_label = s
        .current_channel_id()
        .and_then(|id| s.channels.get(&id))
        .map(|ch| ch.name.as_str())
        .unwrap_or("No channel");
    let status = format!("{} · {}", s.server_connection_label(), channel_label);

    row()
        .key("top-action-bar")
        .w_full()
        .gap(theme::current_space(tok::space::S2))
        .items_center()
        .justify_between()
        .padding(theme::current_space(tok::space::S2))
        .radius(tok::radius::MD)
        .fill(t.card)
        .border(1.0, t.card_border)
        .child(
            row()
                .gap(theme::current_space(tok::space::S2))
                .items_center()
                .child(
                    text("emumble")
                        .key("app-title")
                        .font(type_::TITLE)
                        .color(t.text),
                )
                .child(button(
                    "connect-bookmarks-button",
                    "Connect / Bookmarks",
                    UiAction::OpenBookmarks,
                ))
                .child(badge(
                    "server-channel-status",
                    status,
                    if s.is_connected() {
                        theme::current_accent(4)
                    } else {
                        t.text_secondary
                    },
                    t.control_track,
                )),
        )
        .child(
            row()
                .gap(theme::current_space(tok::space::S1))
                .items_center()
                .child(button(
                    "self-mute-button",
                    if s.self_muted { "Unmute" } else { "Self Mute" },
                    UiAction::ToggleSelfMute,
                ))
                .child(button(
                    "self-deafen-button",
                    if s.self_deafened {
                        "Undeafen"
                    } else {
                        "Self Deafen"
                    },
                    UiAction::ToggleSelfDeaf,
                ))
                .child(button(
                    "share-screen-button",
                    "Share Screen",
                    UiAction::OpenSharePicker,
                ))
                .child(button(
                    "client-certificates-button",
                    "Certificates",
                    UiAction::OpenIdentityManager,
                ))
                .child(button(
                    "settings-button",
                    "Settings",
                    UiAction::OpenSettings,
                )),
        )
}
