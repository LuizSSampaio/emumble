//! TOFU server certificate verification dialog.

use super::super::super::theme;
use rune::tok::{self, type_};
use rune::{El, col, row, text};

use super::super::super::{AppState, UiAction};
use super::super::widgets::{button, line};

pub(super) fn render(s: &AppState) -> Option<El> {
    let tofu = s.pending_tofu.as_ref()?;
    let t = theme::current_theme();
    let mut children = vec![line(
        "tofu-endpoint",
        format!("Server: {}", tofu.endpoint),
        false,
    )];
    if let Some(subject) = &tofu.cert.subject {
        children.push(line("tofu-subject", format!("Subject: {subject}"), true));
    }
    if let Some(issuer) = &tofu.cert.issuer {
        children.push(line("tofu-issuer", format!("Issuer: {issuer}"), true));
    }
    if let Some(valid_until) = &tofu.cert.valid_until {
        children.push(line(
            "tofu-valid-until",
            format!("Valid until: {valid_until}"),
            true,
        ));
    }
    if !s.pending_tofu_san.is_empty() {
        children.push(line(
            "tofu-san",
            format!("SAN: {}", s.pending_tofu_san.join(", ")),
            true,
        ));
    }
    children.push(line(
        "tofu-sha256",
        format!("SHA-256: {}", tofu.cert.sha256_hex),
        false,
    ));
    if let Some(previous) = &tofu.previous_sha256 {
        children.push(
            text(format!(
                "WARNING — Trusted certificate changed. Previous SHA-256: {previous}"
            ))
            .key("tofu-mismatch")
            .font(type_::LABEL)
            .color(theme::current_accent(2))
            .wrap(),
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

    Some(
        col()
            .key("tofu-card")
            .w_full()
            .padding(theme::current_space(tok::space::S3))
            .gap(theme::current_space(tok::space::S1))
            .radius(tok::radius::MD)
            .fill(t.card)
            .border(1.0, theme::current_accent(3))
            .child(
                text("Server Certificate Verification")
                    .font(type_::SECTION)
                    .color(theme::current_accent(3)),
            )
            .children(children),
    )
}
