//! Client Certificate Manager modal with generate/import/export using Rune file dialogs.

use super::super::super::theme;
use std::path::PathBuf;

use emumble_core::IdentityFormatDto;
use rune::file_dialog::FileDialogOptions;
use rune::tok::{self, type_};
use rune::{El, col, row, text};

use super::super::super::{AppState, UiAction};
use super::super::widgets::{button, disabled, line, modal_shell};

pub(super) fn render(s: &AppState) -> Option<El> {
    if !s.identity_manager.open {
        return None;
    }
    let t = theme::current_theme();
    let manager = &s.identity_manager;
    let mut body = vec![line(
        "identity-manager-summary",
        format!(
            "Managed client certificates: {} (auto-generate, import/export .p12/.pem)",
            s.client_identities.len()
        ),
        true,
    )];

    let mut list = col().key("identity-list").w_full().gap(4.0);
    if s.client_identities.is_empty() {
        list = list.child(line(
            "identity-list-empty",
            "No client certificates generated yet.",
            true,
        ));
    }
    for identity in &s.client_identities {
        let id = identity.id.clone();
        let sha1_el = super::super::context_menu::attach_copyable_selection_menu(
            line(
                &format!("identity-sha1-{id}"),
                format!("SHA-1: {}", identity.sha1_hex),
                true,
            )
            .selectable(true),
            "Copy SHA-1 Fingerprint",
            identity.sha1_hex.clone(),
        );
        let sha256_el = super::super::context_menu::attach_copyable_selection_menu(
            line(
                &format!("identity-sha256-{id}"),
                format!("SHA-256: {}", identity.sha256_hex),
                true,
            )
            .selectable(true),
            "Copy SHA-256 Fingerprint",
            identity.sha256_hex.clone(),
        );
        let mut card = super::super::context_menu::attach(
            row()
                .key(format!("identity-row-{id}"))
                .w_full()
                .min_w(0.0)
                .gap(theme::current_space(tok::space::S1))
                .items_center()
                .flex_wrap()
                .padding(theme::current_space(tok::space::S2))
                .radius(tok::radius::SM)
                .clip_rounded(tok::radius::SM)
                .fill(t.control_track),
            super::super::super::ContextTarget::Identity(id.clone()),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .selection_group(true)
                .child(line(
                    &format!("identity-label-{id}"),
                    format!(
                        "{} ({:?}, passphrase={})",
                        identity.label, identity.format, identity.has_passphrase
                    ),
                    false,
                ))
                .child(sha1_el)
                .child(sha256_el),
        );
        let export_pem = UiAction::ExportIdentity {
            id: id.clone(),
            format: IdentityFormatDto::Pem,
            passphrase: None,
        };
        let export_p12 = UiAction::ExportIdentity {
            id: id.clone(),
            format: IdentityFormatDto::Pkcs12,
            passphrase: None,
        };
        card = card
            .child(button(
                &format!("identity-export-pem-{id}"),
                "Export .pem",
                export_pem,
            ))
            .child(button(
                &format!("identity-export-p12-{id}"),
                "Export .p12",
                export_p12,
            ))
            .child(button(
                &format!("identity-remove-{id}"),
                "Remove",
                UiAction::RemoveIdentity { id },
            ));
        list = list.child(card);
    }
    body.push(list);

    body.push(
        col()
            .key("identity-generate-form")
            .w_full()
            .gap(2.0)
            .padding(theme::current_space(tok::space::S2))
            .radius(tok::radius::SM)
            .fill(t.control_track)
            .child(line(
                "identity-generate-fields",
                format!(
                    "Label: {} | Common Name: {} | Algorithm: {:?} | Passphrase: {}",
                    manager.label,
                    manager.common_name,
                    manager.algorithm,
                    if manager.passphrase.is_empty() {
                        "(none)"
                    } else {
                        "(protected)"
                    }
                ),
                false,
            ))
            .child(
                row()
                    .w_full()
                    .min_w(0.0)
                    .gap(theme::current_space(tok::space::S1))
                    .flex_wrap()
                    .child(button(
                        "identity-generate-button",
                        "Generate New Certificate",
                        UiAction::GenerateIdentity {
                            label: manager.label.clone(),
                            common_name: manager.common_name.clone(),
                            algorithm: manager.algorithm,
                            passphrase: (!manager.passphrase.is_empty())
                                .then(|| manager.passphrase.clone()),
                        },
                    ))
                    .child(export_from_dialog(
                        &manager.export_format,
                        &manager.selected,
                    ))
                    .child(import_from_dialog()),
            ),
    );
    if let Some(status) = &manager.status_message {
        body.push(line("identity-status-message", status.clone(), true));
    }

    Some(modal_shell(
        "identity-manager-modal",
        "Client Certificate Manager",
        body,
        UiAction::CloseIdentityManager,
    ))
}

fn export_from_dialog(
    format: &IdentityFormatDto,
    selected: &Option<emumble_core::IdentityId>,
) -> El {
    let fmt = *format;
    let selected = selected.clone();
    let enabled = selected.is_some();
    let extension = match fmt {
        IdentityFormatDto::Pem => "pem",
        IdentityFormatDto::Pkcs12 => "p12",
    };
    let t = theme::current_theme();
    let (fill, border, text_color) = if enabled {
        (t.control_track, t.card_border, t.text)
    } else {
        (disabled::fill(), disabled::border(), disabled::text())
    };
    let el = rune::el()
        .key("identity-export-dialog-button")
        .px(theme::current_space(tok::space::S3))
        .py(theme::current_space(tok::space::S1))
        .radius(tok::radius::SM)
        .fill(fill)
        .border(1.0, border)
        .child(
            text(format!("Export Selected .{extension}"))
                .font(type_::LABEL)
                .color(text_color),
        )
        .on_press(move |s: &mut AppState, tx: &mut rune::Tx| {
            let Some(id) = s
                .identity_manager
                .selected
                .clone()
                .or_else(|| selected.clone())
            else {
                s.identity_manager.status_message = Some("Select a certificate first.".to_owned());
                return;
            };
            let options = FileDialogOptions {
                title: format!("Export client certificate (.{extension})"),
                ..Default::default()
            }
            .filter(format!("Certificate .{extension}"), &[extension]);
            tx.save_file(options, move |s: &mut AppState, result, _| match result {
                Ok(Some(path)) => {
                    s.pending_identity_export_path = Some(path);
                    s.dispatch(UiAction::ExportIdentity {
                        id: id.clone(),
                        format: fmt,
                        passphrase: None,
                    });
                }
                Ok(None) => {}
                Err(err) => {
                    s.identity_manager.status_message =
                        Some(format!("Export dialog failed: {err}"));
                }
            });
        });
    disabled::apply(el, !enabled)
}

fn import_from_dialog() -> El {
    rune::el()
        .key("identity-import-button")
        .px(theme::current_space(tok::space::S3))
        .py(theme::current_space(tok::space::S1))
        .radius(tok::radius::SM)
        .fill(theme::current_theme().control_track)
        .border(1.0, theme::current_theme().card_border)
        .child(
            text("Import .p12 / .pem")
                .font(type_::LABEL)
                .color(theme::current_theme().text),
        )
        .on_press(|_s: &mut AppState, tx: &mut rune::Tx| {
            let options = FileDialogOptions {
                title: "Import client certificate".to_owned(),
                ..Default::default()
            }
            .filter("Certificates (.p12, .pem)", &["p12", "pem"]);
            tx.open_file(options, |s: &mut AppState, result, _| match result {
                Ok(Some(path)) => import_path(s, path),
                Ok(None) => {}
                Err(err) => {
                    s.identity_manager.status_message =
                        Some(format!("Import dialog failed: {err}"));
                }
            });
        })
}

fn import_path(state: &mut AppState, path: PathBuf) {
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(err) => {
            state.identity_manager.status_message = Some(format!("Failed to read file: {err}"));
            return;
        }
    };
    let format = match path.extension().and_then(|ext| ext.to_str()) {
        Some(ext) if ext.eq_ignore_ascii_case("p12") || ext.eq_ignore_ascii_case("pfx") => {
            IdentityFormatDto::Pkcs12
        }
        _ => IdentityFormatDto::Pem,
    };
    let label = if state.identity_manager.label.trim().is_empty() {
        "imported".to_owned()
    } else {
        state.identity_manager.label.clone()
    };
    state.dispatch(UiAction::ImportIdentity {
        label,
        format,
        bytes,
        passphrase: (!state.identity_manager.passphrase.is_empty())
            .then(|| state.identity_manager.passphrase.clone()),
    });
}
