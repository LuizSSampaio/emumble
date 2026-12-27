//! Non-blocking client TLS identity generation and import handlers.

use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use emumble_core::config::{IdentityFormat, IdentityImportRequest, IdentityMaterial};
use emumble_core::events::{
    AppEvent, ClientCertAlgorithmDto, ClientIdentitySummary, IdentityFormatDto, NoticeLevel,
};
use emumble_core::{ConfigStore, EmumbleError, IdentityId};
use emumble_mumble::{generate_self_signed_identity, load_identity_for_tls};

use crate::services::IdentityPassphraseCache;

use super::waker::EventEmitter;

fn current_unix_timestamp() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

pub(in crate::bridge) fn identity_summaries(store: &ConfigStore) -> Vec<ClientIdentitySummary> {
    store
        .identities()
        .iter()
        .map(|meta| ClientIdentitySummary {
            id: meta.id.clone(),
            label: meta.label.clone(),
            common_name: meta.common_name.clone(),
            sha1_hex: meta.sha1_hex.clone(),
            sha256_hex: meta.sha256_hex.clone(),
            format: meta.format.into(),
            has_passphrase: meta.has_passphrase,
        })
        .collect()
}

pub(super) fn spawn_generate_identity(
    config_store: Option<Arc<Mutex<ConfigStore>>>,
    passphrases: IdentityPassphraseCache,
    label: String,
    common_name: String,
    algorithm: ClientCertAlgorithmDto,
    passphrase: Option<String>,
    emitter: EventEmitter,
) {
    let Some(store) = config_store else {
        emitter.emit(AppEvent::Notification {
            level: NoticeLevel::Error,
            message: "Cannot generate client identity without a configuration store.".to_owned(),
        });
        return;
    };

    tokio::spawn(async move {
        let result = tokio::task::spawn_blocking(move || {
            generate_and_persist(
                &store,
                &passphrases,
                label,
                common_name,
                algorithm,
                passphrase,
            )
        })
        .await;

        match result {
            Ok(Ok(summaries)) => {
                emitter.emit(AppEvent::ClientIdentitiesUpdated(summaries));
            }
            Ok(Err(err)) => {
                emitter.emit(AppEvent::Notification {
                    level: NoticeLevel::Error,
                    message: format!("Failed to generate client identity: {err}"),
                });
            }
            Err(err) => {
                emitter.emit(AppEvent::Notification {
                    level: NoticeLevel::Error,
                    message: format!("Identity generation task failed: {err}"),
                });
            }
        }
    });
}

fn generate_and_persist(
    store: &Arc<Mutex<ConfigStore>>,
    passphrases: &IdentityPassphraseCache,
    label: String,
    common_name: String,
    algorithm: ClientCertAlgorithmDto,
    passphrase: Option<String>,
) -> Result<Vec<ClientIdentitySummary>, EmumbleError> {
    let generated =
        generate_self_signed_identity(&common_name, algorithm.into(), passphrase.as_deref())
            .map_err(|err| EmumbleError::Protocol(err.to_string()))?;

    let (format, bytes) = match generated.pkcs12_bundle {
        Some(p12) => (IdentityFormat::Pkcs12, p12),
        None => (IdentityFormat::Pem, generated.pem_bundle),
    };

    let id = IdentityId::new_v4();
    let cached_pass = passphrase.as_ref().filter(|pw| !pw.is_empty()).cloned();
    let req = IdentityImportRequest {
        id: id.clone(),
        label,
        common_name: Some(generated.common_name),
        format,
        material: IdentityMaterial::new(bytes, passphrase)?,
        created_at_unix: current_unix_timestamp(),
    };

    let mut guard = store.lock().unwrap_or_else(|e| e.into_inner());
    guard.import_identity_with_cert_hashes(
        req,
        &generated.leaf_sha1_hex,
        &generated.leaf_sha256_hex,
    )?;
    if let Some(pw) = cached_pass {
        passphrases.insert(id, pw);
    }
    Ok(identity_summaries(&guard))
}

pub(super) fn spawn_import_identity(
    config_store: Option<Arc<Mutex<ConfigStore>>>,
    passphrases: IdentityPassphraseCache,
    label: String,
    format: IdentityFormatDto,
    bytes: Vec<u8>,
    passphrase: Option<String>,
    emitter: EventEmitter,
) {
    let Some(store) = config_store else {
        emitter.emit(AppEvent::Notification {
            level: NoticeLevel::Error,
            message: "Cannot import client identity without a configuration store.".to_owned(),
        });
        return;
    };

    tokio::spawn(async move {
        let result = tokio::task::spawn_blocking(move || {
            import_and_persist(&store, &passphrases, label, format, bytes, passphrase)
        })
        .await;

        match result {
            Ok(Ok(summaries)) => {
                emitter.emit(AppEvent::ClientIdentitiesUpdated(summaries));
            }
            Ok(Err(err)) => {
                emitter.emit(AppEvent::Notification {
                    level: NoticeLevel::Error,
                    message: format!("Failed to import client identity: {err}"),
                });
            }
            Err(err) => {
                emitter.emit(AppEvent::Notification {
                    level: NoticeLevel::Error,
                    message: format!("Identity import task failed: {err}"),
                });
            }
        }
    });
}

fn import_and_persist(
    store: &Arc<Mutex<ConfigStore>>,
    passphrases: &IdentityPassphraseCache,
    label: String,
    format: IdentityFormatDto,
    bytes: Vec<u8>,
    passphrase: Option<String>,
) -> Result<Vec<ClientIdentitySummary>, EmumbleError> {
    let loaded = load_identity_for_tls(&bytes, format.into(), passphrase.as_deref())
        .map_err(|err| EmumbleError::Protocol(err.to_string()))?;

    let id = IdentityId::new_v4();
    let cached_pass = passphrase.as_ref().filter(|pw| !pw.is_empty()).cloned();
    let req = IdentityImportRequest {
        id: id.clone(),
        label,
        common_name: loaded.common_name,
        format: format.into(),
        material: IdentityMaterial::new(bytes, passphrase)?,
        created_at_unix: current_unix_timestamp(),
    };

    let mut guard = store.lock().unwrap_or_else(|e| e.into_inner());
    guard.import_identity_with_cert_hashes(req, &loaded.leaf_sha1_hex, &loaded.leaf_sha256_hex)?;
    if let Some(pw) = cached_pass {
        passphrases.insert(id, pw);
    }
    Ok(identity_summaries(&guard))
}
