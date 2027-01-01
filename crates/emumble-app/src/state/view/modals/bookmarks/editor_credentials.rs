//! Saved credential row fields for the bookmark editor modal.

use rune::tok;
use rune::{El, col, row};

use crate::state::view::context_menu::attach_text_edit_menu;
use crate::state::view::widgets::{button, text_field};
use crate::state::{AppState, BookmarkCredentialDraft, UiAction, theme};

pub(super) fn render_credential_row(idx: usize, credential: &BookmarkCredentialDraft) -> El {
    let username = attach_text_edit_menu(
        text_field(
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
            if let Some(c) = s
                .bookmark_editor
                .as_mut()
                .and_then(|e| e.saved_credentials.get_mut(idx))
            {
                c.sync_username();
            }
        }),
        move |s| {
            Some(
                &mut s
                    .bookmark_editor
                    .as_mut()?
                    .saved_credentials
                    .get_mut(idx)?
                    .username_buf
                    .edit,
            )
        },
        move |s| {
            if let Some(c) = s
                .bookmark_editor
                .as_mut()
                .and_then(|e| e.saved_credentials.get_mut(idx))
            {
                c.sync_username();
            }
        },
    );
    let password = attach_text_edit_menu(
        text_field(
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
            if let Some(c) = s
                .bookmark_editor
                .as_mut()
                .and_then(|e| e.saved_credentials.get_mut(idx))
            {
                c.sync_password();
            }
        }),
        move |s| {
            Some(
                &mut s
                    .bookmark_editor
                    .as_mut()?
                    .saved_credentials
                    .get_mut(idx)?
                    .password_buf
                    .edit,
            )
        },
        move |s| {
            if let Some(c) = s
                .bookmark_editor
                .as_mut()
                .and_then(|e| e.saved_credentials.get_mut(idx))
            {
                c.sync_password();
            }
        },
    );
    row()
        .key(format!("bookmark-editor-credential-{idx}"))
        .w_full()
        .min_w(0.0)
        .gap(theme::current_space(tok::space::S1))
        .items_end()
        .flex_wrap()
        .child(col().grow(1.0).min_w(0.0).gap(2.0).child(username))
        .child(col().grow(1.0).min_w(0.0).gap(2.0).child(password))
        .child(button(
            &format!("bookmark-editor-credential-remove-{idx}"),
            "Remove",
            UiAction::RemoveBookmarkCredential(idx),
        ))
}
