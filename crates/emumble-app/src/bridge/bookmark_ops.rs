//! Bookmark CRUD/reorder command handlers persisting to [`ConfigStore`] or fallback memory.

use std::sync::{Arc, Mutex};

use emumble_core::config::ServerBookmark;
use emumble_core::events::{AppEvent, NoticeLevel};
use emumble_core::{BackendCommand, EmumbleError, ServerId};

use crate::services::LiveServices;

use super::fallback::FallbackState;
use super::waker::EventEmitter;

pub(super) fn try_handle_bookmark_command(
    services: &LiveServices,
    fallback: &Arc<Mutex<FallbackState>>,
    cmd: BackendCommand,
    events: &EventEmitter,
) -> Option<BackendCommand> {
    match cmd {
        BackendCommand::AddBookmark(bookmark) => {
            let res = if let Some(store) = &services.config_store {
                let mut guard = store.lock().unwrap_or_else(|e| e.into_inner());
                guard
                    .add_bookmark(bookmark)
                    .and_then(|()| guard.save_bookmarks())
                    .map(|()| guard.bookmarks().to_vec())
            } else {
                let mut guard = fallback.lock().unwrap_or_else(|e| e.into_inner());
                let res = add_fallback(&mut guard.bookmarks, bookmark);
                res.map(|()| guard.bookmarks.clone())
            };
            emit_result(res, services, fallback, events);
            None
        }
        BackendCommand::UpdateBookmark(bookmark) => {
            let res = if let Some(store) = &services.config_store {
                let mut guard = store.lock().unwrap_or_else(|e| e.into_inner());
                guard
                    .update_bookmark(bookmark)
                    .and_then(|()| guard.save_bookmarks())
                    .map(|()| guard.bookmarks().to_vec())
            } else {
                let mut guard = fallback.lock().unwrap_or_else(|e| e.into_inner());
                let res = update_fallback(&mut guard.bookmarks, bookmark);
                res.map(|()| guard.bookmarks.clone())
            };
            emit_result(res, services, fallback, events);
            None
        }
        BackendCommand::RemoveBookmark { id } => {
            let res = if let Some(store) = &services.config_store {
                let mut guard = store.lock().unwrap_or_else(|e| e.into_inner());
                guard
                    .remove_bookmark(&id)
                    .and_then(|_| guard.save_bookmarks())
                    .map(|()| guard.bookmarks().to_vec())
            } else {
                let mut guard = fallback.lock().unwrap_or_else(|e| e.into_inner());
                let res = remove_fallback(&mut guard.bookmarks, &id);
                res.map(|()| guard.bookmarks.clone())
            };
            emit_result(res, services, fallback, events);
            None
        }
        BackendCommand::ReorderBookmarks { ordered_ids } => {
            let res = if let Some(store) = &services.config_store {
                let mut guard = store.lock().unwrap_or_else(|e| e.into_inner());
                guard
                    .reorder_bookmarks(&ordered_ids)
                    .and_then(|()| guard.save_bookmarks())
                    .map(|()| guard.bookmarks().to_vec())
            } else {
                let mut guard = fallback.lock().unwrap_or_else(|e| e.into_inner());
                let res = reorder_fallback(&mut guard.bookmarks, &ordered_ids);
                res.map(|()| guard.bookmarks.clone())
            };
            emit_result(res, services, fallback, events);
            None
        }
        other => Some(other),
    }
}

fn add_fallback(
    list: &mut Vec<ServerBookmark>,
    bookmark: ServerBookmark,
) -> Result<(), EmumbleError> {
    bookmark.validate()?;
    if list.iter().any(|b| b.id == bookmark.id) {
        return Err(EmumbleError::validation(format!(
            "bookmark '{}' already exists",
            bookmark.id
        )));
    }
    list.push(bookmark);
    Ok(())
}

fn update_fallback(
    list: &mut [ServerBookmark],
    bookmark: ServerBookmark,
) -> Result<(), EmumbleError> {
    bookmark.validate()?;
    let Some(existing) = list.iter_mut().find(|b| b.id == bookmark.id) else {
        return Err(EmumbleError::not_found(format!(
            "bookmark '{}'",
            bookmark.id
        )));
    };
    *existing = bookmark;
    Ok(())
}

fn remove_fallback(list: &mut Vec<ServerBookmark>, id: &ServerId) -> Result<(), EmumbleError> {
    let Some(idx) = list.iter().position(|b| &b.id == id) else {
        return Err(EmumbleError::not_found(format!("bookmark '{id}'")));
    };
    list.remove(idx);
    Ok(())
}

fn reorder_fallback(
    list: &mut [ServerBookmark],
    ordered_ids: &[ServerId],
) -> Result<(), EmumbleError> {
    if ordered_ids.len() != list.len() {
        return Err(EmumbleError::validation(
            "reorder must list every bookmark exactly once",
        ));
    }
    for (target_idx, id) in ordered_ids.iter().enumerate() {
        if ordered_ids.iter().filter(|other| *other == id).count() != 1 {
            return Err(EmumbleError::validation(
                "reorder must list every bookmark exactly once",
            ));
        }
        let Some(current_idx) = list.iter().position(|b| &b.id == id) else {
            return Err(EmumbleError::validation(format!(
                "unknown bookmark id '{id}' in reorder"
            )));
        };
        list.swap(target_idx, current_idx);
    }
    Ok(())
}

fn emit_result(
    res: Result<Vec<ServerBookmark>, EmumbleError>,
    _services: &LiveServices,
    _fallback: &Arc<Mutex<FallbackState>>,
    events: &EventEmitter,
) {
    match res {
        Ok(list) => {
            events.emit(AppEvent::BookmarksUpdated(list));
        }
        Err(err) => {
            events.emit(AppEvent::Notification {
                level: NoticeLevel::Error,
                message: format!("Bookmark operation failed: {err}"),
            });
        }
    }
}
