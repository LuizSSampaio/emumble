//! Bookmark editor form opening, saved-credential rows, and validation/save.

use emumble_core::{ServerBookmark, ServerCredential, ServerEndpointKey, ServerId};

use super::super::super::AppState;
use super::super::super::models::{BookmarkCredentialDraft, BookmarkEditor};

pub(super) fn open(state: &mut AppState, id: Option<ServerId>) -> bool {
    let editor = match id
        .as_ref()
        .and_then(|id| state.bookmarks.iter().find(|b| &b.id == id))
    {
        Some(bookmark) => editor_from_bookmark(bookmark),
        None => BookmarkEditor::default(),
    };
    state.bookmarks_open = true;
    state.bookmark_editor = Some(editor);
    true
}

fn editor_from_bookmark(bookmark: &ServerBookmark) -> BookmarkEditor {
    let mut editor = BookmarkEditor {
        editing: Some(bookmark.id.clone()),
        label: bookmark.label.clone(),
        host: bookmark.host.clone(),
        port: bookmark.port,
        username: bookmark.username.clone(),
        password: bookmark.password.clone().unwrap_or_default(),
        saved_credentials: bookmark
            .saved_credentials
            .iter()
            .map(|credential| {
                BookmarkCredentialDraft::new(
                    credential.username.clone(),
                    credential.password.clone().unwrap_or_default(),
                )
            })
            .collect(),
        identity_id: bookmark.identity_id.clone(),
        auto_connect: bookmark.auto_connect,
        error: None,
        ..BookmarkEditor::default()
    };
    editor.sync_from_fields();
    editor
}

pub(super) fn save(state: &mut AppState) -> bool {
    let Some(mut editor) = state.bookmark_editor.take() else {
        return false;
    };
    editor.collect_fields();
    let bookmark = match build_bookmark(&mut editor) {
        Ok(bookmark) => bookmark,
        Err(message) => {
            editor.error = Some(message);
            state.bookmark_editor = Some(editor);
            return false;
        }
    };
    if let Some(existing) = state.bookmarks.iter_mut().find(|b| b.id == bookmark.id) {
        *existing = bookmark.clone();
        state.queue_command(emumble_core::BackendCommand::UpdateBookmark(bookmark));
    } else {
        state.bookmarks.push(bookmark.clone());
        state.queue_command(emumble_core::BackendCommand::AddBookmark(bookmark));
    }
    state.bookmark_editor = None;
    true
}

fn build_bookmark(editor: &mut BookmarkEditor) -> Result<ServerBookmark, String> {
    let port = editor.port_buf.parse_port(editor.port)?;
    let endpoint = ServerEndpointKey::new(&editor.host, port).map_err(|err| err.to_string())?;
    let username = editor.username.trim().to_owned();
    if username.is_empty() {
        return Err("username cannot be empty".to_owned());
    }
    let id = editor.editing.clone().unwrap_or_else(ServerId::new_v4);
    let mut saved_credentials = Vec::new();
    for (idx, credential) in editor.saved_credentials.iter().enumerate() {
        let saved_username = credential.username.trim().to_owned();
        if saved_username.is_empty() && credential.password.is_empty() {
            continue;
        }
        if saved_username.is_empty() {
            return Err(format!("saved username {} cannot be empty", idx + 1));
        }
        if saved_username == username
            || saved_credentials
                .iter()
                .any(|saved: &ServerCredential| saved.username == saved_username)
        {
            return Err(format!(
                "username '{saved_username}' is saved more than once"
            ));
        }
        saved_credentials.push(ServerCredential::new(
            saved_username,
            (!credential.password.is_empty()).then_some(credential.password.clone()),
        ));
    }
    let bookmark = ServerBookmark {
        id,
        label: editor.label.trim().to_owned(),
        host: endpoint.host().to_owned(),
        port: endpoint.port(),
        username,
        password: (!editor.password.is_empty()).then_some(editor.password.clone()),
        saved_credentials,
        access_tokens: Vec::new(),
        identity_id: editor.identity_id.clone(),
        auto_connect: editor.auto_connect,
        last_channel: None,
    };
    bookmark.validate().map_err(|err| err.to_string())?;
    Ok(bookmark)
}

pub(super) fn add_credential(state: &mut AppState) -> bool {
    let Some(editor) = state.bookmark_editor.as_mut() else {
        return false;
    };
    editor
        .saved_credentials
        .push(BookmarkCredentialDraft::default());
    editor.error = None;
    true
}

pub(super) fn remove_credential(state: &mut AppState, index: usize) -> bool {
    let Some(editor) = state.bookmark_editor.as_mut() else {
        return false;
    };
    if index >= editor.saved_credentials.len() {
        return false;
    }
    editor.saved_credentials.remove(index);
    editor.error = None;
    true
}

pub(super) fn toggle_auto_connect(state: &mut AppState) -> bool {
    let Some(editor) = state.bookmark_editor.as_mut() else {
        return false;
    };
    editor.auto_connect = !editor.auto_connect;
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::UiAction;

    #[test]
    fn save_collects_live_editor_and_credential_buffer_edits() {
        let mut state = AppState::default();
        assert!(state.dispatch(UiAction::OpenBookmarkEditor(None)));
        assert!(state.dispatch(UiAction::AddBookmarkCredential));
        {
            let editor = state.bookmark_editor.as_mut().expect("editor");
            editor.label_buf.edit.text = "Guild".to_owned();
            editor.host_buf.edit.text = "voice.example.org".to_owned();
            editor.port_buf.edit.text = "64740".to_owned();
            editor.username_buf.edit.text = "alice".to_owned();
            editor.password_buf.edit.text = "alice-pw".to_owned();
            editor.saved_credentials[0].username_buf.edit.text = "SuperUser".to_owned();
            editor.saved_credentials[0].password_buf.edit.text = "super-pw".to_owned();
        }
        assert!(state.dispatch(UiAction::SaveBookmarkEditor));
        let bookmark = &state.bookmarks[0];
        assert_eq!(bookmark.label, "Guild");
        assert_eq!(bookmark.host, "voice.example.org");
        assert_eq!(bookmark.port, 64740);
        assert_eq!(bookmark.username, "alice");
        assert_eq!(bookmark.password.as_deref(), Some("alice-pw"));
        assert_eq!(bookmark.saved_credentials[0].username, "SuperUser");
        assert_eq!(
            bookmark.saved_credentials[0].password.as_deref(),
            Some("super-pw")
        );
    }
}
