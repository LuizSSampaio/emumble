//! Non-blocking client TLS identity export and passphrase unlock handlers.

use std::sync::{Arc, Mutex};

use emumble_core::events::{AppEvent, IdentityFormatDto, NoticeLevel};
use emumble_core::{ConfigStore, EmumbleError, IdentityId};
use emumble_mumble::{
    LoadedClientIdentity, export_pem_bundle, export_pkcs12_bundle, load_identity_for_tls,
};

use crate::services::IdentityPassphraseCache;

use super::waker::EventEmitter;

pub(super) fn spawn_export_identity(
    config_store: Option<Arc<Mutex<ConfigStore>>>,
    passphrases: IdentityPassphraseCache,
    id: IdentityId,
    format: IdentityFormatDto,
    passphrase: Option<String>,
    emitter: EventEmitter,
) {
    let Some(store) = config_store else {
        emitter.emit(AppEvent::Notification {
            level: NoticeLevel::Error,
            message: "Cannot export client identity without a configuration store.".to_owned(),
        });
        return;
    };

    tokio::spawn(async move {
        let export_id = id.clone();
        let result = tokio::task::spawn_blocking(move || {
            export_from_store(
                &store,
                &passphrases,
                &export_id,
                format,
                passphrase.as_deref(),
            )
        })
        .await;

        match result {
            Ok(Ok(bytes)) => {
                emitter.emit(AppEvent::ClientIdentityExported { id, format, bytes });
            }
            Ok(Err(err)) => {
                emitter.emit(AppEvent::Notification {
                    level: NoticeLevel::Error,
                    message: format!("Failed to export client identity: {err}"),
                });
            }
            Err(err) => {
                emitter.emit(AppEvent::Notification {
                    level: NoticeLevel::Error,
                    message: format!("Identity export task failed: {err}"),
                });
            }
        }
    });
}

pub(super) fn spawn_unlock_identity(
    config_store: Option<Arc<Mutex<ConfigStore>>>,
    passphrases: IdentityPassphraseCache,
    id: IdentityId,
    passphrase: String,
    emitter: EventEmitter,
) {
    let Some(store) = config_store else {
        emitter.emit(AppEvent::Notification {
            level: NoticeLevel::Error,
            message: "Cannot unlock client identity without a configuration store.".to_owned(),
        });
        return;
    };

    tokio::spawn(async move {
        let result = tokio::task::spawn_blocking(move || {
            unlock_and_cache(&store, &passphrases, &id, passphrase)
        })
        .await;

        match result {
            Ok(Ok(label)) => {
                emitter.emit(AppEvent::Notification {
                    level: NoticeLevel::Info,
                    message: format!("Unlocked client identity '{label}'."),
                });
            }
            Ok(Err(err)) => {
                emitter.emit(AppEvent::Notification {
                    level: NoticeLevel::Error,
                    message: format!("Failed to unlock client identity: {err}"),
                });
            }
            Err(err) => {
                emitter.emit(AppEvent::Notification {
                    level: NoticeLevel::Error,
                    message: format!("Identity unlock task failed: {err}"),
                });
            }
        }
    });
}

fn load_stored_for_export(
    raw_bytes: &[u8],
    stored_format: emumble_core::config::IdentityFormat,
    cached: Option<&str>,
    requested: Option<&str>,
) -> Result<LoadedClientIdentity, EmumbleError> {
    let mut last_err = None;
    for candidate in [cached, requested, None] {
        match load_identity_for_tls(raw_bytes, stored_format.into(), candidate) {
            Ok(loaded) => return Ok(loaded),
            Err(err) => last_err = Some(err),
        }
    }
    Err(EmumbleError::Protocol(
        last_err
            .map(|e| e.to_string())
            .unwrap_or_else(|| "failed to decode client identity".to_owned()),
    ))
}

fn export_from_store(
    store: &Arc<Mutex<ConfigStore>>,
    passphrases: &IdentityPassphraseCache,
    id: &IdentityId,
    target_format: IdentityFormatDto,
    passphrase: Option<&str>,
) -> Result<Vec<u8>, EmumbleError> {
    let (stored_format, raw_bytes) = {
        let guard = store.lock().unwrap_or_else(|e| e.into_inner());
        let meta = guard
            .identity(id)
            .ok_or_else(|| EmumbleError::not_found(format!("identity '{id}'")))?
            .clone();
        let bytes = guard.read_identity_bytes(id)?;
        (meta.format, bytes)
    };

    let cached = passphrases.get(id);
    let loaded = load_stored_for_export(&raw_bytes, stored_format, cached.as_deref(), passphrase)?;

    match target_format {
        IdentityFormatDto::Pem => export_pem_bundle(&loaded.chain, &loaded.key)
            .map_err(|err| EmumbleError::Protocol(err.to_string())),
        IdentityFormatDto::Pkcs12 => export_pkcs12_bundle(
            &loaded.chain,
            &loaded.key,
            loaded.common_name.as_deref(),
            passphrase,
        )
        .map_err(|err| EmumbleError::Protocol(err.to_string())),
    }
}

fn unlock_and_cache(
    store: &Arc<Mutex<ConfigStore>>,
    passphrases: &IdentityPassphraseCache,
    id: &IdentityId,
    passphrase: String,
) -> Result<String, EmumbleError> {
    let (label, stored_format, raw_bytes) = {
        let guard = store.lock().unwrap_or_else(|e| e.into_inner());
        let meta = guard
            .identity(id)
            .ok_or_else(|| EmumbleError::not_found(format!("identity '{id}'")))?
            .clone();
        let bytes = guard.read_identity_bytes(id)?;
        (meta.label, meta.format, bytes)
    };

    let _loaded = load_identity_for_tls(&raw_bytes, stored_format.into(), Some(&passphrase))
        .map_err(|err| EmumbleError::Protocol(err.to_string()))?;
    passphrases.insert(id.clone(), passphrase);
    Ok(label)
}
