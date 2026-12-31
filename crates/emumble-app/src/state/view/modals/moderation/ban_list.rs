//! Ban list viewer with refresh, per-entry removal, and apply controls.

use rune::tok;
use rune::{El, col, row};

use crate::state::AppState;
use crate::state::theme;
use crate::state::view::widgets::{button, line, modal_shell};

pub(super) fn render(s: &AppState) -> El {
    let mut rows = col().key("ban-list-entries").w_full().gap(4.0);
    if s.moderation.ban_list_draft.is_empty() {
        rows = rows.child(line("ban-list-empty", "Ban list is empty.", true));
    }
    for (idx, entry) in s.moderation.ban_list_draft.iter().enumerate() {
        rows = rows.child(
            row()
                .key(format!("ban-entry-row-{idx}"))
                .w_full()
                .items_center()
                .gap(4.0)
                .child(line(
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
                ))
                .child(button(
                    &format!("ban-entry-remove-{idx}"),
                    "Remove",
                    crate::state::UiAction::RemoveBanEntry(idx),
                )),
        );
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
                crate::state::UiAction::OpenBanList,
            ))
            .child(button(
                "ban-list-replace",
                "Apply Ban List",
                crate::state::UiAction::ReplaceBanList(s.moderation.ban_list_draft.clone()),
            ))
            .child(button(
                "ban-list-close",
                "Close",
                crate::state::UiAction::CloseBanList,
            )),
    ];
    modal_shell(
        "ban-list-modal",
        "Ban List",
        body,
        crate::state::UiAction::CloseBanList,
    )
}
