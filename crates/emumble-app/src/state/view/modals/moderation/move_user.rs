//! Channel picker modal for moving a user with Mumble Move permission.

use rune::tok;
use rune::{El, col, row};

use crate::state::theme;
use crate::state::view::widgets::{button, line, modal_shell};
use crate::state::{AppState, MoveUserDialog, UiAction};

pub(super) fn render(s: &AppState, dialog: &MoveUserDialog) -> El {
    let channels = &s.channels;
    let mut list = col().key("move-user-channels").w_full().gap(4.0);
    if channels.is_empty() {
        list = list.child(line("move-user-empty", "No channels available.", true));
    }
    for channel in channels.values() {
        let label = format!("#{} {}", channel.id, channel.name);
        list = list.child(button(
            &format!("move-user-channel-{}", channel.id),
            label,
            UiAction::AdminMoveToChannel {
                session: dialog.session,
                channel_id: channel.id,
            },
        ));
    }
    let body = vec![
        line(
            "move-user-target",
            format!("User: {} (session {})", dialog.username, dialog.session),
            false,
        ),
        line(
            "move-user-current",
            format!("Current Channel ID: {}", dialog.current_channel),
            true,
        ),
        list,
        row()
            .key("move-user-actions")
            .w_full()
            .min_w(0.0)
            .gap(theme::current_space(tok::space::S1))
            .flex_wrap()
            .child(button(
                "move-user-cancel",
                "Cancel",
                UiAction::CloseMoveUserDialog,
            )),
    ];
    modal_shell(
        "move-user-modal",
        "Move User to Channel",
        body,
        UiAction::CloseMoveUserDialog,
    )
}
