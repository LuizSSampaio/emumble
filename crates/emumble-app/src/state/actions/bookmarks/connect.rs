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
    let mut credential = if index == 0 {
        ServerCredential::new(bookmark.username.clone(), bookmark.password.clone())
    } else {
        bookmark.saved_credentials.get(index - 1)?.clone()
    };
    credential.password = credential.password.filter(|value| !value.is_empty());
    Some(credential)
}

pub(super) fn connect_quick(state: &mut AppState) -> bool {
    state.quick_connect.collect_fields();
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

#[cfg(test)]
mod tests {
    use super::*;
    use emumble_core::ServerId;

    #[test]
    fn quick_connect_collects_live_field_edits_before_building_command() {
        let mut state = AppState::default();
        state.quick_connect.host_buf.edit.text = "voice.example.org".to_owned();
        state.quick_connect.port_buf.edit.text = "64740".to_owned();
        state.quick_connect.username_buf.edit.text = "SuperUser".to_owned();
        state.quick_connect.password_buf.edit.text = "super-secret".to_owned();

        assert!(connect_quick(&mut state));
        let commands = state.take_pending_commands();
        assert!(matches!(
            commands.as_slice(),
            [BackendCommand::Connect {
                bookmark_id: None,
                endpoint,
                username,
                password: Some(password),
                ..
            }] if endpoint.host() == "voice.example.org"
                && endpoint.port() == 64740
                && username == "SuperUser"
                && password == "super-secret"
        ));
    }

    #[test]
    fn saved_credential_without_password_does_not_inherit_base_password() {
        let mut state = AppState::default();
        let id = ServerId::new_v4();
        let mut bookmark = ServerBookmark::new("Server", "voice.example.org", "alice").unwrap();
        bookmark.id = id.clone();
        bookmark.password = Some("base-secret".to_owned());
        bookmark.saved_credentials = vec![ServerCredential::new("bob", None)];
        state.bookmarks.push(bookmark);

        assert!(connect_bookmark_credential(&mut state, id, 1));
        let commands = state.take_pending_commands();
        assert!(matches!(
            commands.as_slice(),
            [BackendCommand::Connect { username, password: None, .. }] if username == "bob"
        ));
    }
}
