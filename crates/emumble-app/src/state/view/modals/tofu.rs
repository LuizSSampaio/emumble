//! TOFU server certificate verification dialog.

use super::super::super::theme;
use rune::tok::{self, type_};
use rune::{El, col, row, text};

use super::super::super::{AppState, UiAction};
use super::super::widgets::{button, line};

pub(super) fn render(s: &AppState) -> Option<El> {
    let tofu = s.pending_tofu.as_ref()?;
    let t = theme::current_theme();
    let mut details =
        vec![line("tofu-endpoint", format!("Server: {}", tofu.endpoint), false).selectable(true)];
    if let Some(subject) = &tofu.cert.subject {
        details.push(line("tofu-subject", format!("Subject: {subject}"), true).selectable(true));
    }
    if let Some(issuer) = &tofu.cert.issuer {
        details.push(line("tofu-issuer", format!("Issuer: {issuer}"), true).selectable(true));
    }
    if let Some(valid_until) = &tofu.cert.valid_until {
        details.push(
            line(
                "tofu-valid-until",
                format!("Valid until: {valid_until}"),
                true,
            )
            .selectable(true),
        );
    }
    if !s.pending_tofu_san.is_empty() {
        details.push(
            line(
                "tofu-san",
                format!("SAN: {}", s.pending_tofu_san.join(", ")),
                true,
            )
            .selectable(true),
        );
    }
    let sha256_el = super::super::context_menu::attach_copyable_selection_menu(
        line(
            "tofu-sha256",
            format!("SHA-256: {}", tofu.cert.sha256_hex),
            false,
        )
        .selectable(true),
        "Copy SHA-256 Fingerprint",
        tofu.cert.sha256_hex.clone(),
    );
    details.push(sha256_el);
    let mut children = vec![
        col()
            .key("tofu-details")
            .w_full()
            .gap(2.0)
            .selection_group(true)
            .children(details),
    ];
    if let Some(previous) = &tofu.previous_sha256 {
        children.push(
            text(format!(
                "WARNING — Trusted certificate changed. Previous SHA-256: {previous}"
            ))
            .key("tofu-mismatch")
            .font(type_::LABEL)
            .color(theme::current_accent(2))
            .wrap_anywhere(),
        );
    }
    children.push(
        row()
            .key("tofu-actions")
            .gap(theme::current_space(tok::space::S1))
            .child(button(
                "tofu-trust-remember",
                "Trust & Remember",
                UiAction::AcceptTofu { remember: true },
            ))
            .child(button(
                "tofu-trust-session",
                "Trust for This Session",
                UiAction::AcceptTofu { remember: false },
            ))
            .child(button(
                "tofu-disconnect",
                "Disconnect",
                UiAction::RejectTofu,
            )),
    );

    Some(super::super::context_menu::attach(
        col()
            .key("tofu-card")
            .w_full()
            .min_w(0.0)
            .padding(theme::current_space(tok::space::S3))
            .gap(theme::current_space(tok::space::S1))
            .radius(tok::radius::MD)
            .clip_rounded(tok::radius::MD)
            .fill(t.card)
            .border(1.0, theme::current_accent(3))
            .child(
                text("Server Certificate Verification")
                    .font(type_::SECTION)
                    .color(theme::current_accent(3)),
            )
            .children(children),
        super::super::super::ContextTarget::TofuCert,
    ))
}
