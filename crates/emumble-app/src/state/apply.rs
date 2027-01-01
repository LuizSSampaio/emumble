//! Pure [`AppEvent`] state reducer for [`AppState`].

use emumble_core::{AppEvent, ConnectionPhase, NoticeLevel};

use super::{AppState, PendingTofuChallenge};

mod audio;
mod phase6;
mod session;
mod vdo;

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
        AppEvent::ConnectionStateChanged(phase) => session::apply_connection_phase(state, phase),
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
            let own_channel = snapshot
                .users
                .iter()
                .find(|user| user.session == snapshot.own_session)
                .map(|user| user.channel_id);
            state.channel_tree.active_channel = own_channel;
            if let Some(ch) = own_channel {
                state.channel_tree.selected_channel = Some(ch);
            }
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
            state.apply_chat_route();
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
            let own = state
                .server_snapshot
                .as_ref()
                .is_some_and(|snapshot| snapshot.own_session == user.session);
            let previous_channel = state.channel_tree.active_channel;
            let channel_id = user.channel_id;
            state.users.insert(user.session, user);
            if own && previous_channel != Some(channel_id) {
                state.channel_tree.active_channel = Some(channel_id);
                state.chat.watched_streams.clear();
                state.stage.focused_stream = None;
                state.apply_chat_route();
            }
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
            state.push_chat_message(msg);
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
            let mut changed = state.ban_list != bans;
            if changed {
                state.ban_list = bans.clone();
            }
            if state.moderation.ban_list_open && state.moderation.ban_list_draft != bans {
                state.moderation.ban_list_draft = bans;
                changed = true;
            }
            changed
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
        phase6_event @ (AppEvent::BookmarksUpdated(_)
        | AppEvent::SettingsUpdated(_)
        | AppEvent::ColorSchemesUpdated(_)
        | AppEvent::UpdateStatusChanged(_)
        | AppEvent::CaptureSourcesUpdated { .. }
        | AppEvent::CaptureThumbnailUpdated { .. }) => {
            phase6::apply_phase6_event(state, phase6_event)
        }
        audio_event @ (AppEvent::AudioDevicesUpdated { .. }
        | AppEvent::AudioMeterUpdated(_)
        | AppEvent::AudioMixerUpdated(_)
        | AppEvent::AudioHealthUpdated(_)
        | AppEvent::PttStatusChanged(_)) => audio::apply_audio_event(state, audio_event),
        vdo_event @ (AppEvent::VdoSignalingStateChanged(_)
        | AppEvent::VdoDiscoveredStreamsUpdated { .. }
        | AppEvent::VdoStreamUpdated(_)
        | AppEvent::VdoStreamMetricsUpdated { .. }
        | AppEvent::VdoStreamFrameAvailable { .. }
        | AppEvent::VdoPasswordRequired { .. }) => vdo::apply_vdo_event(state, vdo_event),
    }
}
