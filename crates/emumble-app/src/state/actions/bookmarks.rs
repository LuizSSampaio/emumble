//! Bookmark, connection, TOFU, and client-identity UI actions.

mod connect;
mod editor;

use emumble_core::{BackendCommand, ServerEndpointKey};

use super::{AppState, UiAction};

pub(super) fn dispatch(state: &mut AppState, action: UiAction) -> bool {
    match action {
        UiAction::OpenBookmarks => {
            if state.bookmarks_open {
                return false;
            }
            state.quick_connect.sync_from_fields();
            state.bookmarks_open = true;
            true
        }
        UiAction::CloseBookmarks => {
            let had = state.bookmarks_open || state.bookmark_editor.is_some();
            state.bookmarks_open = false;
            state.bookmark_editor = None;
            had
        }
        UiAction::OpenBookmarkEditor(id) => editor::open(state, id),
        UiAction::CloseBookmarkEditor => state.bookmark_editor.take().is_some(),
        UiAction::SaveBookmarkEditor => editor::save(state),
        UiAction::AddBookmarkCredential => editor::add_credential(state),
        UiAction::RemoveBookmarkCredential(index) => editor::remove_credential(state, index),
        UiAction::ToggleBookmarkAutoConnect => editor::toggle_auto_connect(state),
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
        UiAction::ConnectBookmark(id) => connect::connect_bookmark(state, id),
        UiAction::ConnectBookmarkCredential { id, index } => {
            connect::connect_bookmark_credential(state, id, index)
        }
        UiAction::ConnectQuick => connect::connect_quick(state),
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
