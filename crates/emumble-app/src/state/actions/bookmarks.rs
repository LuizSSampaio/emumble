//! Bookmark, connection, TOFU, and client-identity UI actions.

use emumble_core::{BackendCommand, ServerBookmark, ServerEndpointKey, ServerId};

use super::super::models::{BookmarkEditor, UiEffect};
use super::{AppState, UiAction};

pub(super) fn dispatch(state: &mut AppState, action: UiAction) -> bool {
    match action {
        UiAction::OpenBookmarks => {
            if state.bookmarks_open {
                return false;
            }
            state.bookmarks_open = true;
            true
        }
        UiAction::CloseBookmarks => {
            let had = state.bookmarks_open || state.bookmark_editor.is_some();
            state.bookmarks_open = false;
            state.bookmark_editor = None;
            had
        }
        UiAction::OpenBookmarkEditor(id) => {
            let editor = match id
                .as_ref()
                .and_then(|id| state.bookmarks.iter().find(|b| &b.id == id))
            {
                Some(bookmark) => BookmarkEditor {
                    editing: Some(bookmark.id.clone()),
                    label: bookmark.label.clone(),
                    host: bookmark.host.clone(),
                    port: bookmark.port,
                    username: bookmark.username.clone(),
                    password: bookmark.password.clone().unwrap_or_default(),
                    identity_id: bookmark.identity_id.clone(),
                    auto_connect: bookmark.auto_connect,
                    error: None,
                },
                None => BookmarkEditor::default(),
            };
            state.bookmarks_open = true;
            state.bookmark_editor = Some(editor);
            true
        }
        UiAction::CloseBookmarkEditor => state.bookmark_editor.take().is_some(),
        UiAction::SaveBookmarkEditor => save_bookmark_editor(state),
        UiAction::DeleteBookmark(id) => {
            let before = state.bookmarks.len();
            state.bookmarks.retain(|b| b.id != id);
            state.queue_command(BackendCommand::RemoveBookmark { id });
            state.bookmarks.len() != before
        }
        UiAction::MoveBookmark { id, offset } => {
            let Some(index) = state.bookmarks.iter().position(|b| b.id == id) else {
                return false;
            };
            let target = index as isize + isize::from(offset);
            if target < 0 || target >= state.bookmarks.len() as isize {
                return false;
            }
            let target = target as usize;
            state.bookmarks.swap(index, target);
            let ordered_ids = state.bookmarks.iter().map(|b| b.id.clone()).collect();
            state.queue_command(BackendCommand::ReorderBookmarks { ordered_ids });
            true
        }
        UiAction::ConnectBookmark(id) => connect_bookmark(state, id),
        UiAction::ConnectQuick => connect_quick(state),
        UiAction::PingBookmark(id) => {
            let Some(endpoint) = state.bookmark_endpoint(&id) else {
                return false;
            };
            state.queue_command(BackendCommand::PingServer { endpoint });
            true
        }
        UiAction::PingAllBookmarks => {
            let endpoints: Vec<_> = state
                .bookmarks
                .iter()
                .filter_map(|b| ServerEndpointKey::new(&b.host, b.port).ok())
                .collect();
            let had = !endpoints.is_empty();
            for endpoint in endpoints {
                state.queue_command(BackendCommand::PingServer { endpoint });
            }
            had
        }
        UiAction::AcceptTofu { remember } => tofu_decision(state, true, remember),
        UiAction::RejectTofu => tofu_decision(state, false, false),
        UiAction::OpenIdentityManager => {
            if state.identity_manager.open {
                return false;
            }
            state.identity_manager.open = true;
            true
        }
        UiAction::CloseIdentityManager => {
            let had = state.identity_manager.open;
            state.identity_manager.open = false;
            had
        }
        UiAction::GenerateIdentity {
            label,
            common_name,
            algorithm,
            passphrase,
        } => {
            state.queue_command(BackendCommand::GenerateClientIdentity {
                label: label.clone(),
                common_name,
                algorithm,
                passphrase: passphrase.filter(|p| !p.is_empty()),
            });
            state.identity_manager.status_message =
                Some(format!("Generating identity '{label}'..."));
            true
        }
        UiAction::ImportIdentity {
            label,
            format,
            bytes,
            passphrase,
        } => {
            state.queue_command(BackendCommand::ImportClientIdentity {
                label,
                format,
                bytes,
                passphrase: passphrase.filter(|p| !p.is_empty()),
            });
            state.identity_manager.status_message = Some("Importing client identity...".to_owned());
            true
        }
        UiAction::ExportIdentity {
            id,
            format,
            passphrase,
        } => {
            state.queue_command(BackendCommand::ExportClientIdentity {
                id,
                format,
                passphrase: passphrase.filter(|p| !p.is_empty()),
            });
            state.identity_manager.status_message = Some("Exporting client identity...".to_owned());
            true
        }
        UiAction::RemoveIdentity { id } => {
            state.queue_command(BackendCommand::RemoveClientIdentity { id });
            state.identity_manager.status_message = Some("Removing client identity...".to_owned());
            true
        }
        UiAction::UnlockIdentity { id, passphrase } => {
            state.queue_command(BackendCommand::UnlockClientIdentity { id, passphrase });
            true
        }
        _ => unreachable!("non-bookmark action routed to actions::bookmarks"),
    }
}

fn save_bookmark_editor(state: &mut AppState) -> bool {
    let Some(editor) = state.bookmark_editor.clone() else {
        return false;
    };
    let endpoint = match ServerEndpointKey::new(&editor.host, editor.port) {
        Ok(endpoint) => endpoint,
        Err(err) => {
            set_editor_error(state, err.to_string());
            return false;
        }
    };
    if editor.username.trim().is_empty() {
        set_editor_error(state, "username cannot be empty".to_owned());
        return false;
    }
    let id = editor.editing.clone().unwrap_or_else(ServerId::new_v4);
    let bookmark = ServerBookmark {
        id: id.clone(),
        label: editor.label.trim().to_owned(),
        host: endpoint.host().to_owned(),
        port: endpoint.port(),
        username: editor.username.trim().to_owned(),
        password: (!editor.password.is_empty()).then_some(editor.password.clone()),
        access_tokens: Vec::new(),
        identity_id: editor.identity_id.clone(),
        auto_connect: editor.auto_connect,
        last_channel: None,
    };
    if let Err(err) = bookmark.validate() {
        set_editor_error(state, err.to_string());
        return false;
    }
    if let Some(existing) = state.bookmarks.iter_mut().find(|b| b.id == id) {
        *existing = bookmark.clone();
        state.queue_command(BackendCommand::UpdateBookmark(bookmark));
    } else {
        state.bookmarks.push(bookmark.clone());
        state.queue_command(BackendCommand::AddBookmark(bookmark));
    }
    state.bookmark_editor = None;
    true
}

fn set_editor_error(state: &mut AppState, message: String) {
    if let Some(editor) = &mut state.bookmark_editor {
        editor.error = Some(message);
    }
}

fn connect_bookmark(state: &mut AppState, id: ServerId) -> bool {
    let Some(bookmark) = state.bookmarks.iter().find(|b| b.id == id).cloned() else {
        return false;
    };
    let Ok(endpoint) = ServerEndpointKey::new(&bookmark.host, bookmark.port) else {
        return false;
    };
    state.queue_command(BackendCommand::Connect {
        bookmark_id: Some(id),
        endpoint,
        username: bookmark.username,
        password: bookmark.password,
        identity_id: bookmark.identity_id,
    });
    state.bookmarks_open = false;
    true
}

fn connect_quick(state: &mut AppState) -> bool {
    let form = state.quick_connect.clone();
    let endpoint = match ServerEndpointKey::new(&form.host, form.port) {
        Ok(endpoint) => endpoint,
        Err(err) => {
            state.quick_connect.error = Some(err.to_string());
            return false;
        }
    };
    if form.username.trim().is_empty() {
        state.quick_connect.error = Some("username cannot be empty".to_owned());
        return false;
    }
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

fn tofu_decision(state: &mut AppState, accept: bool, remember: bool) -> bool {
    let Some(pending) = state.pending_tofu.take() else {
        return false;
    };
    let endpoint = pending.endpoint;
    let sha256_hex = pending.cert.sha256_hex;
    state.pending_tofu_san.clear();
    state.connection_phase = if accept {
        emumble_core::ConnectionPhase::Connecting
    } else {
        emumble_core::ConnectionPhase::Disconnected
    };
    state.queue_command(BackendCommand::TofuDecision {
        endpoint,
        sha256_hex,
        remember,
        accept,
    });
    true
}
