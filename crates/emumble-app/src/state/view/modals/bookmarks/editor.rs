//! Bookmark editor popup with editable server fields and saved username/password rows.

use super::super::super::super::theme;

use rune::tok::{self, type_};
use rune::{El, ScrollSpec, col, row, text};

#[path = "editor_credentials.rs"]
mod editor_credentials;

use super::super::super::super::{AppState, UiAction};
use super::super::super::context_menu::attach_text_edit_menu;
use super::super::super::widgets::{
    button, button_enabled, input_row, line, popup_shell, text_field,
};

pub(super) fn render(s: &AppState) -> Option<El> {
    let editor = s.bookmark_editor.as_ref()?;
    let invalid = editor.error.is_some();

    let label = attach_text_edit_menu(
        text_field(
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
        }),
        |s| Some(&mut s.bookmark_editor.as_mut()?.label_buf.edit),
        |s| {
            if let Some(editor) = s.bookmark_editor.as_mut() {
                editor.sync_label();
            }
        },
    );
    let host = attach_text_edit_menu(
        text_field(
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
        }),
        |s| Some(&mut s.bookmark_editor.as_mut()?.host_buf.edit),
        |s| {
            if let Some(editor) = s.bookmark_editor.as_mut() {
                editor.sync_host();
            }
        },
    );
    let port = attach_text_edit_menu(
        text_field(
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
        }),
        |s| Some(&mut s.bookmark_editor.as_mut()?.port_buf.edit),
        |s| {
            if let Some(editor) = s.bookmark_editor.as_mut() {
                editor.sync_port();
            }
        },
    );
    let username = attach_text_edit_menu(
        text_field(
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
        }),
        |s| Some(&mut s.bookmark_editor.as_mut()?.username_buf.edit),
        |s| {
            if let Some(editor) = s.bookmark_editor.as_mut() {
                editor.sync_username();
            }
        },
    );
    let password = attach_text_edit_menu(
        text_field(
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
        }),
        |s| Some(&mut s.bookmark_editor.as_mut()?.password_buf.edit),
        |s| {
            if let Some(editor) = s.bookmark_editor.as_mut() {
                editor.sync_password();
            }
        },
    );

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
        credentials = credentials.child(editor_credentials::render_credential_row(idx, credential));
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
                .wrap_anywhere(),
        );
    }
    body.push(
        row()
            .key("bookmark-editor-actions")
            .w_full()
            .min_w(0.0)
            .gap(theme::current_space(tok::space::S1))
            .flex_wrap()
            .child(button_enabled(
                "bookmark-editor-save",
                "Save Bookmark",
                UiAction::SaveBookmarkEditor,
                !editor.host.trim().is_empty()
                    && !editor.username.trim().is_empty()
                    && editor.port > 0,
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
