//! Kick/Ban dialog, Ban List viewer/editor, and Create/Edit Channel modal.

use super::super::super::theme;
use rune::tok::{self, type_};
use rune::{El, col, row, text};

use super::super::super::{AppState, UiAction};
use super::super::widgets::{button, line, modal_shell};

pub(super) fn render(s: &AppState) -> Option<El> {
    if let Some(dialog) = &s.moderation.kick_ban {
        return Some(render_kick_ban(dialog));
    }
    if s.moderation.ban_list_open {
        return Some(render_ban_list(s));
    }
    s.moderation
        .channel_editor
        .as_ref()
        .map(render_channel_editor)
}

fn render_kick_ban(dialog: &super::super::super::KickBanDialog) -> El {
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
        line(
            "kickban-reason",
            format!("Reason: {}", dialog.reason),
            false,
        ),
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
            .gap(theme::current_space(tok::space::S1))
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

fn render_ban_list(s: &AppState) -> El {
    let mut rows = col().key("ban-list-entries").w_full().gap(4.0);
    if s.moderation.ban_list_draft.is_empty() {
        rows = rows.child(line("ban-list-empty", "Ban list is empty.", true));
    }
    for (idx, entry) in s.moderation.ban_list_draft.iter().enumerate() {
        rows = rows.child(line(
            &format!("ban-entry-{idx}"),
            format!(
                "{}/{} {} | reason: {} | hash: {}",
                entry.address_cidr,
                entry.mask_bits,
                entry.name.as_deref().unwrap_or("(no name)"),
                entry.reason.as_deref().unwrap_or("(none)"),
                entry.hash.as_deref().unwrap_or("(none)")
            ),
            false,
        ));
    }
    let body = vec![
        line(
            "ban-list-summary",
            format!("Bans: {}", s.moderation.ban_list_draft.len()),
            true,
        ),
        rows,
        row()
            .key("ban-list-actions")
            .gap(theme::current_space(tok::space::S1))
            .child(button(
                "ban-list-query",
                "Refresh Ban List",
                UiAction::OpenBanList,
            ))
            .child(button(
                "ban-list-replace",
                "Apply Ban List",
                UiAction::ReplaceBanList(s.moderation.ban_list_draft.clone()),
            ))
            .child(button("ban-list-close", "Close", UiAction::CloseBanList)),
    ];
    modal_shell("ban-list-modal", "Ban List", body, UiAction::CloseBanList)
}

fn render_channel_editor(editor: &super::super::super::ChannelEditorState) -> El {
    let title = if editor.editing_channel.is_some() {
        "Edit Channel"
    } else {
        "Create Channel"
    };
    let mut body = vec![
        line(
            "channel-editor-name",
            format!("Name: {}", editor.name),
            false,
        ),
        line(
            "channel-editor-description",
            format!("Description: {}", editor.description),
            true,
        ),
        line(
            "channel-editor-parent",
            format!("Parent Channel ID: {}", editor.parent_id),
            true,
        ),
        line(
            "channel-editor-temporary",
            format!("Temporary: {}", editor.temporary),
            true,
        ),
        line(
            "channel-editor-position",
            format!("Position: {}", editor.position),
            true,
        ),
        line(
            "channel-editor-max-users",
            format!(
                "Max Users: {}",
                editor
                    .max_users
                    .map_or_else(|| "Unlimited".to_owned(), |n| n.to_string())
            ),
            true,
        ),
    ];
    if let Some(err) = &editor.error {
        body.push(
            text(err.clone())
                .key("channel-editor-error")
                .font(type_::LABEL)
                .color(theme::current_accent(2)),
        );
    }
    body.push(
        row()
            .key("channel-editor-actions")
            .gap(theme::current_space(tok::space::S1))
            .child(button(
                "channel-editor-save",
                if editor.editing_channel.is_some() {
                    "Save Channel"
                } else {
                    "Create Channel"
                },
                UiAction::SubmitChannelEditor,
            ))
            .child(button(
                "channel-editor-cancel",
                "Cancel",
                UiAction::CloseChannelEditor,
            )),
    );
    modal_shell(
        "channel-editor-modal",
        title,
        body,
        UiAction::CloseChannelEditor,
    )
}
