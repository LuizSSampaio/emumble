//! Context menus for TOFU server certificates, client identities, and ban list entries.

use emumble_core::{IdentityFormatDto, IdentityId};

use super::super::super::super::{AppState, UiAction, theme};
use super::super::super::icons;
use super::super::{ContextMenuEntry, FloatingContextMenu};

pub(in crate::state::view::context_menu) fn populate_tofu_cert(
    s: &AppState,
    menu: &mut FloatingContextMenu,
) {
    let Some(tofu) = s.pending_tofu.as_ref() else {
        menu.push(ContextMenuEntry::secondary(
            "context-tofu-missing",
            "No certificate prompt active.",
        ));
        return;
    };
    let mut details = vec![
        format!("Server: {}", tofu.endpoint),
        format!("SHA-256: {}", tofu.cert.sha256_hex),
    ];
    if let Some(subject) = &tofu.cert.subject {
        details.push(format!("Subject: {subject}"));
    }
    if let Some(issuer) = &tofu.cert.issuer {
        details.push(format!("Issuer: {issuer}"));
    }
    if let Some(valid_until) = &tofu.cert.valid_until {
        details.push(format!("Valid until: {valid_until}"));
    }
    if !s.pending_tofu_san.is_empty() {
        details.push(format!("SAN: {}", s.pending_tofu_san.join(", ")));
    }
    menu.push(ContextMenuEntry::header(
        "context-tofu-title",
        "Server Certificate",
    ));
    menu.push(ContextMenuEntry::copy_text(
        "context-tofu-copy-sha256",
        "Copy SHA-256 Fingerprint",
        tofu.cert.sha256_hex.clone(),
    ));
    menu.push(ContextMenuEntry::copy_text(
        "context-tofu-copy-endpoint",
        "Copy Server Endpoint",
        tofu.endpoint.to_string(),
    ));
    menu.push(ContextMenuEntry::copy_text(
        "context-tofu-copy-details",
        "Copy Certificate Details",
        details.join("\n"),
    ));
}

pub(in crate::state::view::context_menu) fn populate_identity(
    s: &AppState,
    id: &IdentityId,
    menu: &mut FloatingContextMenu,
) {
    let blue = theme::current_accent(0);
    let red = theme::current_accent(2);
    let Some(identity) = s.client_identities.iter().find(|item| &item.id == id) else {
        menu.push(ContextMenuEntry::secondary(
            "context-identity-missing",
            "Certificate no longer present.",
        ));
        return;
    };
    menu.push(ContextMenuEntry::header(
        "context-identity-title",
        identity.label.clone(),
    ));
    menu.push(ContextMenuEntry::copy_text(
        "context-identity-copy-sha256",
        "Copy SHA-256 Fingerprint",
        identity.sha256_hex.clone(),
    ));
    menu.push(ContextMenuEntry::copy_text(
        "context-identity-copy-sha1",
        "Copy SHA-1 Fingerprint",
        identity.sha1_hex.clone(),
    ));
    menu.push(ContextMenuEntry::action(
        "context-identity-export-pem",
        "Export .pem",
        &icons::DOWNLOAD,
        blue,
        UiAction::ExportIdentity {
            id: id.clone(),
            format: IdentityFormatDto::Pem,
            passphrase: None,
        },
    ));
    menu.push(ContextMenuEntry::action(
        "context-identity-export-p12",
        "Export .p12",
        &icons::DOWNLOAD,
        blue,
        UiAction::ExportIdentity {
            id: id.clone(),
            format: IdentityFormatDto::Pkcs12,
            passphrase: None,
        },
    ));
    menu.push(ContextMenuEntry::divider("context-identity-divider"));
    menu.push(ContextMenuEntry::action(
        "context-identity-remove",
        "Remove Certificate",
        &icons::TRASH,
        red,
        UiAction::RemoveIdentity { id: id.clone() },
    ));
}

pub(in crate::state::view::context_menu) fn populate_ban_entry(
    s: &AppState,
    idx: usize,
    menu: &mut FloatingContextMenu,
) {
    let red = theme::current_accent(2);
    let Some(entry) = s.moderation.ban_list_draft.get(idx) else {
        menu.push(ContextMenuEntry::secondary(
            "context-ban-missing",
            "Ban entry no longer present.",
        ));
        return;
    };
    let cidr = format!("{}/{}", entry.address_cidr, entry.mask_bits);
    let details = format!(
        "{cidr} {} | reason: {} | hash: {}",
        entry.name.as_deref().unwrap_or("(no name)"),
        entry.reason.as_deref().unwrap_or("(none)"),
        entry.hash.as_deref().unwrap_or("(none)")
    );
    menu.push(ContextMenuEntry::header("context-ban-title", cidr.clone()));
    menu.push(ContextMenuEntry::copy_text(
        "context-ban-copy-ip",
        "Copy IP / CIDR",
        cidr,
    ));
    if let Some(hash) = &entry.hash {
        menu.push(ContextMenuEntry::copy_text(
            "context-ban-copy-hash",
            "Copy Certificate Hash",
            hash.clone(),
        ));
    }
    menu.push(ContextMenuEntry::copy_text(
        "context-ban-copy-details",
        "Copy Ban Details",
        details,
    ));
    menu.push(ContextMenuEntry::divider("context-ban-divider"));
    menu.push(ContextMenuEntry::action(
        "context-ban-remove",
        "Remove Ban Entry",
        &icons::TRASH,
        red,
        UiAction::RemoveBanEntry(idx),
    ));
}
