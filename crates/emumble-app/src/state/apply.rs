//! Pure [`AppEvent`] state reducer for [`AppState`].

use emumble_core::{AppEvent, ConnectionPhase, NoticeLevel};

use super::{AppState, MAX_CHAT_MESSAGES, PendingTofuChallenge};

mod audio;

pub(super) fn apply_event(state: &mut AppState, event: AppEvent) -> bool {
    match event {
        AppEvent::BackendReady => {
            if state.backend_ready {
                false
            } else {
                state.backend_ready = true;
                true
            }
        }
        AppEvent::ConnectionStateChanged(phase) => apply_connection_phase(state, phase),
        AppEvent::TofuChallenge {
            endpoint,
            cert,
            previous_sha256,
        } => {
            let challenge = PendingTofuChallenge {
                endpoint,
                cert,
                previous_sha256,
            };
            if state.connection_phase == ConnectionPhase::TofuPromptRequired
                && state.pending_tofu.as_ref() == Some(&challenge)
            {
                false
            } else {
                state.connection_phase = ConnectionPhase::TofuPromptRequired;
                state.pending_tofu = Some(challenge);
                state.pending_tofu_san.clear();
                true
            }
        }
        AppEvent::TofuCertDetails {
            endpoint,
            sha256_hex,
            san,
        } => {
            let matches_pending = state.connection_phase == ConnectionPhase::TofuPromptRequired
                && state.pending_tofu.as_ref().is_none_or(|pending| {
                    pending.endpoint == endpoint && pending.cert.sha256_hex == sha256_hex
                });
            if matches_pending && state.pending_tofu_san != san {
                state.pending_tofu_san = san;
                true
            } else {
                false
            }
        }
        AppEvent::Notification { level, message } => {
            state.push_notification(level, message);
            true
        }
        AppEvent::ServerPingSucceeded { endpoint, summary } => {
            state.ping_results.insert(endpoint, summary);
            true
        }
        AppEvent::ServerPingFailed { endpoint, reason } => {
            state.ping_results.remove(&endpoint);
            state.push_notification(
                NoticeLevel::Warning,
                format!("Server ping failed for {endpoint}: {reason}"),
            );
            true
        }
        AppEvent::ServerSynced(snapshot) => {
            state.channels = snapshot
                .channels
                .iter()
                .map(|ch| (ch.id, ch.clone()))
                .collect();
            state.users = snapshot
                .users
                .iter()
                .map(|user| (user.session, user.clone()))
                .collect();
            state.permissions = snapshot.permissions.iter().copied().collect();
            state.server_snapshot = Some(snapshot);
            true
        }
        AppEvent::ChannelUpdated(channel) => {
            state.channels.insert(channel.id, channel);
            true
        }
        AppEvent::ChannelRemoved { channel_id } => {
            let removed_ch = state.channels.remove(&channel_id).is_some();
            let removed_perm = state.permissions.remove(&channel_id).is_some();
            removed_ch || removed_perm
        }
        AppEvent::UserUpdated(user) => {
            state.users.insert(user.session, user);
            true
        }
        AppEvent::UserRemoved { session, .. } => {
            let removed_user = state.users.remove(&session).is_some();
            let removed_speaker = state.speaking_sessions.remove(&session);
            let removed_stats = state.user_stats.remove(&session).is_some();
            removed_user || removed_speaker || removed_stats
        }
        AppEvent::ServerConfigUpdated(config) => {
            if let Some(snapshot) = &mut state.server_snapshot {
                if snapshot.config == config {
                    false
                } else {
                    snapshot.config = config;
                    true
                }
            } else {
                false
            }
        }
        AppEvent::PermissionsUpdated {
            channel_id,
            permissions,
        } => state.permissions.insert(channel_id, permissions) != Some(permissions),
        AppEvent::PermissionDenied(denied) => {
            let reason = denied
                .reason
                .as_deref()
                .filter(|r| !r.is_empty())
                .unwrap_or("operation not permitted");
            state.push_notification(
                NoticeLevel::Warning,
                format!("Permission denied ({}): {reason}", denied.deny_type),
            );
            true
        }
        AppEvent::TextMessageReceived(msg) => {
            let excess = (state.chat_messages.len() + 1).saturating_sub(MAX_CHAT_MESSAGES);
            if excess > 0 {
                state.chat_messages.drain(0..excess);
            }
            state.chat_messages.push_back(msg);
            true
        }
        AppEvent::UserStatsReceived(stats) => {
            state.user_stats.insert(stats.session, stats);
            true
        }
        AppEvent::UserListReceived(list) => {
            if state.registered_users == list {
                false
            } else {
                state.registered_users = list;
                true
            }
        }
        AppEvent::BanListReceived(bans) => {
            if state.ban_list == bans {
                false
            } else {
                state.ban_list = bans;
                true
            }
        }
        AppEvent::VoiceTransportChanged(kind) => {
            if state.voice_transport == Some(kind) {
                false
            } else {
                state.voice_transport = Some(kind);
                true
            }
        }
        AppEvent::SpeakerVoiceState { session, speaking } => {
            if speaking {
                state.speaking_sessions.insert(session)
            } else {
                state.speaking_sessions.remove(&session)
            }
        }
        AppEvent::VoiceLinkMetrics(metrics) => {
            if state.voice_metrics.as_ref() == Some(&metrics) {
                false
            } else {
                state.voice_metrics = Some(metrics);
                true
            }
        }
        AppEvent::ClientIdentitiesUpdated(list) => {
            if state.client_identities == list {
                false
            } else {
                state.client_identities = list;
                true
            }
        }
        AppEvent::ClientIdentityExported { id, format, bytes } => {
            state.last_exported_identity = Some((id, format, bytes));
            true
        }
        audio_event @ (AppEvent::AudioDevicesUpdated { .. }
        | AppEvent::AudioMeterUpdated(_)
        | AppEvent::AudioMixerUpdated(_)
        | AppEvent::AudioHealthUpdated(_)
        | AppEvent::PttStatusChanged(_)) => audio::apply_audio_event(state, audio_event),
    }
}

fn apply_connection_phase(state: &mut AppState, phase: ConnectionPhase) -> bool {
    let phase_changed = state.connection_phase != phase;
    state.connection_phase = phase;

    let cleared_tofu = if phase != ConnectionPhase::TofuPromptRequired {
        let had_tofu = state.pending_tofu.take().is_some();
        let had_san = !state.pending_tofu_san.is_empty();
        state.pending_tofu_san.clear();
        had_tofu || had_san
    } else {
        false
    };

    let cleared_session = if phase == ConnectionPhase::Disconnected {
        clear_live_session_fields(state)
    } else {
        false
    };

    phase_changed || cleared_tofu || cleared_session
}

fn clear_live_session_fields(state: &mut AppState) -> bool {
    let had_any = state.server_snapshot.is_some()
        || !state.channels.is_empty()
        || !state.users.is_empty()
        || !state.permissions.is_empty()
        || !state.chat_messages.is_empty()
        || !state.user_stats.is_empty()
        || !state.registered_users.is_empty()
        || !state.ban_list.is_empty()
        || state.voice_transport.is_some()
        || !state.speaking_sessions.is_empty()
        || state.voice_metrics.is_some();

    state.server_snapshot = None;
    state.channels.clear();
    state.users.clear();
    state.permissions.clear();
    state.chat_messages.clear();
    state.user_stats.clear();
    state.registered_users.clear();
    state.ban_list.clear();
    state.voice_transport = None;
    state.speaking_sessions.clear();
    state.voice_metrics = None;

    had_any
}
