//! Bookmark editor popup with editable server fields and saved username/password rows.

use super::super::super::super::theme;

use rune::tok::{self, type_};
use rune::{El, ScrollSpec, col, row, text};

use super::super::super::super::{AppState, UiAction};
use super::super::super::widgets::{button, input_row, line, popup_shell, text_field};

pub(super) fn render(s: &AppState) -> Option<El> {
    let editor = s.bookmark_editor.as_ref()?;
    let invalid = editor.error.is_some();

    let label = text_field(
        "bookmark-editor-label",
        &editor.label_buf.edit,
        "Label",
        "My Server",
        false,
    )
    .on_edit_opt(rune::edit_access_opt(|s: &mut AppState| {
        Some(&mut s.bookmark_editor.as_mut()?.label_buf.edit)
    }))
    .on_input_change(|s: &mut AppState, _| {
        if let Some(editor) = s.bookmark_editor.as_mut() {
            editor.sync_label();
        }
    });
    let host = text_field(
        "bookmark-editor-host",
        &editor.host_buf.edit,
        "Server address",
        "voice.example.com or IP",
        invalid,
    )
    .on_edit_opt(rune::edit_access_opt(|s: &mut AppState| {
        Some(&mut s.bookmark_editor.as_mut()?.host_buf.edit)
    }))
    .on_input_change(|s: &mut AppState, _| {
        if let Some(editor) = s.bookmark_editor.as_mut() {
            editor.sync_host();
        }
    });
    let port = text_field(
        "bookmark-editor-port",
        &editor.port_buf.edit,
        "Port",
        "64738",
        invalid,
    )
    .on_edit_opt(rune::edit_access_opt(|s: &mut AppState| {
        Some(&mut s.bookmark_editor.as_mut()?.port_buf.edit)
    }))
    .on_input_change(|s: &mut AppState, _| {
        if let Some(editor) = s.bookmark_editor.as_mut() {
            editor.sync_port();
        }
    });
    let username = text_field(
        "bookmark-editor-username",
        &editor.username_buf.edit,
        "Username",
        "alice",
        invalid,
    )
    .on_edit_opt(rune::edit_access_opt(|s: &mut AppState| {
        Some(&mut s.bookmark_editor.as_mut()?.username_buf.edit)
    }))
    .on_input_change(|s: &mut AppState, _| {
        if let Some(editor) = s.bookmark_editor.as_mut() {
            editor.sync_username();
        }
    });
    let password = text_field(
        "bookmark-editor-password",
        &editor.password_buf.edit,
        "Password",
        "Optional password",
        false,
    )
    .on_edit_opt(rune::edit_access_opt(|s: &mut AppState| {
        Some(&mut s.bookmark_editor.as_mut()?.password_buf.edit)
    }))
    .on_input_change(|s: &mut AppState, _| {
        if let Some(editor) = s.bookmark_editor.as_mut() {
            editor.sync_password();
        }
    });

    let mut credentials = col()
        .key("bookmark-editor-credentials")
        .w_full()
        .gap(4.0)
        .max_h(230.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .child(line(
            "bookmark-editor-credentials-title",
            "Saved Usernames on This Server",
            false,
        ))
        .child(line(
            "bookmark-editor-credentials-help",
            "Each saved username keeps its own password and gets a Connect button in the bookmark list.",
            true,
        ));
    if editor.saved_credentials.is_empty() {
        credentials = credentials.child(line(
            "bookmark-editor-credentials-empty",
            "No additional saved usernames yet.",
            true,
        ));
    }
    for (idx, credential) in editor.saved_credentials.iter().enumerate() {
        credentials = credentials.child(render_credential_row(idx, credential));
    }

    let mut body = vec![
        col()
            .key("bookmark-editor-form")
            .w_full()
            .gap(4.0)
            .child(input_row("bookmark-editor-label", "Label", label))
            .child(input_row(
                "bookmark-editor-host",
                "Server Address / IP",
                host,
            ))
            .child(input_row("bookmark-editor-port", "Port", port))
            .child(input_row("bookmark-editor-username", "Username", username))
            .child(input_row("bookmark-editor-password", "Password", password))
            .child(button(
                "bookmark-editor-auto-connect",
                format!("Auto-connect: {}", editor.auto_connect),
                UiAction::ToggleBookmarkAutoConnect,
            )),
        credentials,
        button(
            "bookmark-editor-add-credential",
            "Add Another Username",
            UiAction::AddBookmarkCredential,
        ),
    ];
    if let Some(err) = &editor.error {
        body.push(
            text(err.clone())
                .key("bookmark-editor-error")
                .font(type_::LABEL)
                .color(theme::current_accent(2))
                .wrap(),
        );
    }
    body.push(
        row()
            .key("bookmark-editor-actions")
            .gap(theme::current_space(tok::space::S1))
            .child(button(
                "bookmark-editor-save",
                "Save Bookmark",
                UiAction::SaveBookmarkEditor,
            ))
            .child(button(
                "bookmark-editor-cancel",
                "Cancel",
                UiAction::CloseBookmarkEditor,
            )),
    );
    Some(popup_shell(
        "bookmark-editor-modal",
        if editor.editing.is_some() {
            "Edit Bookmark"
        } else {
            "New Bookmark"
        },
        body,
        UiAction::CloseBookmarkEditor,
        "connect-bookmarks-button",
    ))
}

fn render_credential_row(
    idx: usize,
    credential: &super::super::super::super::BookmarkCredentialDraft,
) -> El {
    let username = text_field(
        &format!("bookmark-editor-credential-username-{idx}"),
        &credential.username_buf.edit,
        "Username",
        "Second username",
        false,
    )
    .on_edit_opt(rune::edit_access_opt(move |s: &mut AppState| {
        Some(
            &mut s
                .bookmark_editor
                .as_mut()?
                .saved_credentials
                .get_mut(idx)?
                .username_buf
                .edit,
        )
    }))
    .on_input_change(move |s: &mut AppState, _| {
        if let Some(credential) = s
            .bookmark_editor
            .as_mut()
            .and_then(|editor| editor.saved_credentials.get_mut(idx))
        {
            credential.sync_username();
        }
    });
    let password = text_field(
        &format!("bookmark-editor-credential-password-{idx}"),
        &credential.password_buf.edit,
        "Password",
        "Password for this username",
        false,
    )
    .on_edit_opt(rune::edit_access_opt(move |s: &mut AppState| {
        Some(
            &mut s
                .bookmark_editor
                .as_mut()?
                .saved_credentials
                .get_mut(idx)?
                .password_buf
                .edit,
        )
    }))
    .on_input_change(move |s: &mut AppState, _| {
        if let Some(credential) = s
            .bookmark_editor
            .as_mut()
            .and_then(|editor| editor.saved_credentials.get_mut(idx))
        {
            credential.sync_password();
        }
    });
    row()
        .key(format!("bookmark-editor-credential-{idx}"))
        .w_full()
        .gap(theme::current_space(tok::space::S1))
        .items_end()
        .child(col().grow(1.0).gap(2.0).child(username))
        .child(col().grow(1.0).gap(2.0).child(password))
        .child(button(
            &format!("bookmark-editor-credential-remove-{idx}"),
            "Remove",
            UiAction::RemoveBookmarkCredential(idx),
        ))
}
