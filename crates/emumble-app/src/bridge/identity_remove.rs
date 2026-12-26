//! Client identity removal handler.

use std::sync::{Arc, Mutex};

use emumble_core::events::{AppEvent, NoticeLevel};
use emumble_core::{ConfigStore, IdentityId};

use crate::services::IdentityPassphraseCache;

use super::identity_ops::identity_summaries;
use super::waker::EventEmitter;

pub(super) fn spawn_remove_identity(
    config_store: Option<Arc<Mutex<ConfigStore>>>,
    passphrases: IdentityPassphraseCache,
    id: IdentityId,
    emitter: EventEmitter,
) {
    let Some(store) = config_store else {
        emitter.emit(AppEvent::Notification {
            level: NoticeLevel::Error,
            message: "Cannot remove client identity without a configuration store.".to_owned(),
        });
        return;
    };
    tokio::spawn(async move {
        let remove_id = id.clone();
        let result = tokio::task::spawn_blocking(move || {
            let mut guard = store.lock().unwrap_or_else(|e| e.into_inner());
            guard.remove_identity(&remove_id)?;
            passphrases.remove(&remove_id);
            Ok::<_, emumble_core::EmumbleError>(identity_summaries(&guard))
        })
        .await;
        match result {
            Ok(Ok(list)) => {
                emitter.emit(AppEvent::ClientIdentitiesUpdated(list));
            }
            Ok(Err(err)) => {
                emitter.emit(AppEvent::Notification {
                    level: NoticeLevel::Error,
                    message: format!("Failed to remove client identity: {err}"),
                });
            }
            Err(err) => {
                emitter.emit(AppEvent::Notification {
                    level: NoticeLevel::Error,
                    message: format!("Identity removal task failed: {err}"),
                });
            }
        }
    });
}
