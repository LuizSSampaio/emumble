//! Quick Connect and saved-bookmark connection actions.

use emumble_core::{BackendCommand, ServerBookmark, ServerCredential, ServerEndpointKey, ServerId};

use super::super::super::AppState;
use super::super::super::models::UiEffect;

pub(super) fn connect_bookmark(state: &mut AppState, id: ServerId) -> bool {
    connect_bookmark_credential(state, id, 0)
}

pub(super) fn connect_bookmark_credential(
    state: &mut AppState,
    id: ServerId,
    index: usize,
) -> bool {
    let Some(bookmark) = state.bookmarks.iter().find(|b| b.id == id).cloned() else {
        return false;
    };
    let Some(credential) = credential_at(&bookmark, index) else {
        return false;
    };
    let Ok(endpoint) = ServerEndpointKey::new(&bookmark.host, bookmark.port) else {
        return false;
    };
    state.queue_command(BackendCommand::Connect {
        bookmark_id: Some(id),
        endpoint,
        username: credential.username,
        password: credential.password,
        identity_id: bookmark.identity_id,
    });
    state.bookmarks_open = false;
    state.bookmark_editor = None;
    true
}

pub(super) fn credential_at(bookmark: &ServerBookmark, index: usize) -> Option<ServerCredential> {
    if index == 0 {
        Some(ServerCredential::new(
            bookmark.username.clone(),
            bookmark.password.clone(),
        ))
    } else {
        bookmark.saved_credentials.get(index - 1).cloned()
    }
}

pub(super) fn connect_quick(state: &mut AppState) -> bool {
    state.quick_connect.sync_from_fields();
    let current_port = state.quick_connect.port;
    let port = match state.quick_connect.port_buf.parse_port(current_port) {
        Ok(port) => port,
        Err(message) => {
            state.quick_connect.error = Some(message);
            return false;
        }
    };
    let endpoint = match ServerEndpointKey::new(&state.quick_connect.host, port) {
        Ok(endpoint) => endpoint,
        Err(err) => {
            state.quick_connect.error = Some(err.to_string());
            return false;
        }
    };
    if state.quick_connect.username.trim().is_empty() {
        state.quick_connect.error = Some("username cannot be empty".to_owned());
        return false;
    }
    let form = state.quick_connect.clone();
    state.quick_connect.port = port;
    state.quick_connect.error = None;
    state.queue_effect(UiEffect::ShowWindow);
    state.queue_command(BackendCommand::Connect {
        bookmark_id: None,
        endpoint,
        username: form.username.trim().to_owned(),
        password: (!form.password.is_empty()).then_some(form.password),
        identity_id: form.identity_id,
    });
    true
}
