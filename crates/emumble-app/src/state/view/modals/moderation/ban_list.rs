//! Ban list viewer with refresh, per-entry removal, and apply controls.

use rune::tok;
use rune::{El, col, row};

use crate::state::AppState;
use crate::state::theme;
use crate::state::view::widgets::{button, line, modal_shell};

pub(super) fn render(s: &AppState) -> El {
    let mut rows = col()
        .key("ban-list-entries")
        .w_full()
        .gap(4.0)
        .selection_group(true);
    if s.moderation.ban_list_draft.is_empty() {
        rows = rows.child(line("ban-list-empty", "Ban list is empty.", true));
    }
    for (idx, entry) in s.moderation.ban_list_draft.iter().enumerate() {
        let entry_text = format!(
            "{}/{} {} | reason: {} | hash: {}",
            entry.address_cidr,
            entry.mask_bits,
            entry.name.as_deref().unwrap_or("(no name)"),
            entry.reason.as_deref().unwrap_or("(none)"),
            entry.hash.as_deref().unwrap_or("(none)")
        );
        let entry_el = crate::state::view::context_menu::attach_copyable_selection_menu(
            line(&format!("ban-entry-{idx}"), entry_text.clone(), false).selectable(true),
            "Copy Ban Details",
            entry_text,
        );
        rows = rows.child(crate::state::view::context_menu::attach(
            row()
                .key(format!("ban-entry-row-{idx}"))
                .w_full()
                .min_w(0.0)
                .items_center()
                .gap(4.0)
                .child(entry_el.grow(1.0).min_w(0.0))
                .child(button(
                    &format!("ban-entry-remove-{idx}"),
                    "Remove",
                    crate::state::UiAction::RemoveBanEntry(idx),
                )),
            crate::state::ContextTarget::BanEntry(idx),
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
            .w_full()
            .min_w(0.0)
            .gap(theme::current_space(tok::space::S1))
            .flex_wrap()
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
