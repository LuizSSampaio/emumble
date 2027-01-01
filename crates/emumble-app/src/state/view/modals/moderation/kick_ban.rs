//! Kick and ban dialog with editable reason input.

use rune::tok::{self, type_};
use rune::{El, row, text};

use crate::state::theme;
use crate::state::view::context_menu::attach_text_edit_menu;
use crate::state::view::widgets::{button, input_row, line, modal_shell, text_field};
use crate::state::{AppState, KickBanDialog, UiAction};

pub(super) fn render(dialog: &KickBanDialog) -> El {
    let invalid = dialog.error.is_some();
    let reason = attach_text_edit_menu(
        text_field(
            "kickban-reason",
            &dialog.reason_buf.edit,
            "Reason",
            "Reason for this action",
            invalid,
        )
        .on_edit_opt(rune::edit_access_opt(|s: &mut AppState| {
            Some(&mut s.moderation.kick_ban.as_mut()?.reason_buf.edit)
        }))
        .on_input_change(|s: &mut AppState, _| {
            if let Some(dialog) = s.moderation.kick_ban.as_mut() {
                dialog.sync_reason();
            }
        }),
        |s| Some(&mut s.moderation.kick_ban.as_mut()?.reason_buf.edit),
        |s| {
            if let Some(dialog) = s.moderation.kick_ban.as_mut() {
                dialog.sync_reason();
            }
        },
    );
    let mut body = vec![
        line(
            "kickban-target",
            format!("User: {} (session {})", dialog.username, dialog.session),
            false,
        ),
        line(
            "kickban-action",
            if dialog.ban {
                "Action: Ban User".to_owned()
            } else {
                "Action: Kick User".to_owned()
            },
            true,
        ),
        input_row("kickban-reason", "Reason", reason),
    ];
    if dialog.ban {
        body.push(line(
            "kickban-duration",
            format!(
                "Duration: {}",
                dialog
                    .duration_secs
                    .map_or_else(|| "Permanent".to_owned(), |s| format!("{s} seconds"))
            ),
            true,
        ));
        body.push(line(
            "kickban-ip-mask",
            format!(
                "IP Mask: {}",
                dialog
                    .ip_mask
                    .as_deref()
                    .unwrap_or("(none / certificate identity)")
            ),
            true,
        ));
    }
    if let Some(err) = &dialog.error {
        body.push(
            text(err.clone())
                .key("kickban-error")
                .font(type_::LABEL)
                .color(theme::current_accent(2)),
        );
    }
    body.push(
        row()
            .key("kickban-actions")
            .w_full()
            .min_w(0.0)
            .gap(theme::current_space(tok::space::S1))
            .flex_wrap()
            .child(button(
                "kickban-submit",
                if dialog.ban { "Ban User" } else { "Kick User" },
                UiAction::SubmitKickBanDialog,
            ))
            .child(button(
                "kickban-cancel",
                "Cancel",
                UiAction::CloseKickBanDialog,
            )),
    );
    modal_shell(
        "kickban-modal",
        if dialog.ban { "Ban User" } else { "Kick User" },
        body,
        UiAction::CloseKickBanDialog,
    )
}
