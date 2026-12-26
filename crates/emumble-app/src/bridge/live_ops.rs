//! Non-blocking Phase 2/3 connect, TOFU decision, UDP ping, and session command helpers.

mod lifecycle;

use std::sync::Arc;

use emumble_core::{
    AppEvent, BackendCommand, IdentityId, NoticeLevel, ServerEndpointKey, ServerId,
    ServerPingSummary,
};
use emumble_mumble::{LiveMumbleClient, MumbleClient, MumbleConnectRequest, TofuResolution};

use crate::services::LiveServices;

use self::lifecycle::LifecycleJob;
pub(super) use self::lifecycle::LifecycleQueue;
use super::waker::EventEmitter;

pub(super) struct ConnectParams {
    pub(super) bookmark_id: Option<ServerId>,
    pub(super) endpoint: ServerEndpointKey,
    pub(super) username: String,
    pub(super) password: Option<String>,
    pub(super) identity_id: Option<IdentityId>,
}

pub(super) fn spawn_connect(
    services: &LiveServices,
    lifecycle: &mut LifecycleQueue,
    params: ConnectParams,
    events: &EventEmitter,
) {
    let ConnectParams {
        bookmark_id,
        endpoint,
        username,
        mut password,
        mut identity_id,
    } = params;
    let normalized_endpoint = match ServerEndpointKey::new(endpoint.host(), endpoint.port()) {
        Ok(valid) => valid,
        Err(err) => {
            events.emit(AppEvent::Notification {
                level: NoticeLevel::Error,
                message: format!("Invalid server endpoint: {err}"),
            });
            return;
        }
    };

    let mut access_tokens = Vec::new();
    if let (Some(id), Some(store)) = (bookmark_id.as_ref(), services.config_store.as_ref()) {
        let guard = store.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(bm) = guard.bookmark(id) {
            if password.is_none() {
                password = bm.password.clone();
            }
            access_tokens = bm.access_tokens.clone();
            if identity_id.is_none() {
                identity_id = bm.identity_id.clone();
            }
        }
    }

    let mut req = MumbleConnectRequest::new(normalized_endpoint, username);
    if let Some(pw) = password {
        req = req.with_password(pw);
    }
    if !access_tokens.is_empty() {
        req = req.with_access_tokens(access_tokens);
    }
    if let Some(id) = identity_id {
        req = req.with_identity(id);
    }

    if let Err(err) = req.validate() {
        events.emit(AppEvent::Notification {
            level: NoticeLevel::Error,
            message: err.to_string(),
        });
        return;
    }

    let gen_id = services.next_lifecycle_gen();
    services.set_pending_connect(true);
    services.audio_bridge.set_active_bookmark_id(bookmark_id);
    lifecycle.enqueue(services, events, LifecycleJob::Connect { gen_id, req });
}

pub(super) fn spawn_tofu_decision(
    services: &LiveServices,
    lifecycle: &mut LifecycleQueue,
    endpoint: ServerEndpointKey,
    sha256_hex: String,
    remember: bool,
    accept: bool,
    events: &EventEmitter,
) {
    let normalized_endpoint = match ServerEndpointKey::new(endpoint.host(), endpoint.port()) {
        Ok(valid) => valid,
        Err(err) => {
            events.emit(AppEvent::Notification {
                level: NoticeLevel::Error,
                message: format!("Invalid server endpoint: {err}"),
            });
            return;
        }
    };

    if !is_valid_even_hex(&sha256_hex) {
        events.emit(AppEvent::Notification {
            level: NoticeLevel::Error,
            message: "Invalid certificate SHA-256 fingerprint.".to_owned(),
        });
        return;
    }

    let gen_id = services.next_lifecycle_gen();
    if accept {
        services.set_pending_connect(true);
    }
    let decision = TofuResolution {
        endpoint: normalized_endpoint,
        sha256_hex,
        remember,
        accept,
    };
    lifecycle.enqueue(services, events, LifecycleJob::Tofu { gen_id, decision });
}

pub(super) fn spawn_disconnect(
    services: &LiveServices,
    lifecycle: &mut LifecycleQueue,
    events: &EventEmitter,
) {
    let gen_id = services.next_lifecycle_gen();
    services.set_pending_connect(false);
    services.audio_bridge.set_active_bookmark_id(None);
    lifecycle.enqueue(services, events, LifecycleJob::Disconnect { gen_id });
}

pub(super) fn spawn_ping_server(
    mumble: &Arc<LiveMumbleClient>,
    endpoint: ServerEndpointKey,
    events: &EventEmitter,
) {
    let normalized = match ServerEndpointKey::new(endpoint.host(), endpoint.port()) {
        Ok(valid) => valid,
        Err(err) => {
            events.emit(AppEvent::ServerPingFailed {
                endpoint,
                reason: format!("Invalid server endpoint: {err}"),
            });
            return;
        }
    };

    let mumble = Arc::clone(mumble);
    let emitter = events.clone();
    tokio::spawn(async move {
        match MumbleClient::ping_server(&*mumble, normalized.clone()).await {
            Ok(info) => {
                emitter.emit(AppEvent::ServerPingSucceeded {
                    endpoint: normalized,
                    summary: ServerPingSummary {
                        version: info.version,
                        users: info.users,
                        max_users: info.max_users,
                        allowed_bandwidth: info.allowed_bandwidth,
                        rtt_ms: info.rtt_ms,
                    },
                });
            }
            Err(err) => {
                emitter.emit(AppEvent::ServerPingFailed {
                    endpoint: normalized,
                    reason: err.to_string(),
                });
            }
        }
    });
}

pub(super) fn spawn_session_command(
    mumble: &Arc<LiveMumbleClient>,
    cmd: BackendCommand,
    events: &EventEmitter,
) {
    let mumble = Arc::clone(mumble);
    let emitter = events.clone();
    tokio::spawn(async move {
        if let Err(err) = mumble.dispatch_session_command(&cmd) {
            emitter.emit(AppEvent::Notification {
                level: NoticeLevel::Error,
                message: err.to_string(),
            });
        }
    });
}

fn is_valid_even_hex(raw: &str) -> bool {
    !raw.is_empty() && raw.len().is_multiple_of(2) && raw.bytes().all(|b| b.is_ascii_hexdigit())
}
