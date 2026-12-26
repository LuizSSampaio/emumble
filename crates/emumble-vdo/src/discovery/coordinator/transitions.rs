//! Internal `TextMessage` ingestion and stream state mutation helpers.

use std::collections::BTreeSet;

use emumble_core::events::SanitizedTextMessage;

use super::ChannelStreamLifecycle;
use crate::discovery::{DiscoveredChannelStream, LifecycleAction, LocalShareConfig, ParsedVdoLink};
use crate::protocol::sanitize::{PasswordMode, sanitize_password};

impl ChannelStreamLifecycle {
    pub(super) fn insert_local_stream_entry(&mut self, share: &LocalShareConfig) {
        let publisher_name = self
            .own_session
            .and_then(|s| self.users.get(&s).map(|u| u.name.clone()));
        let password_protected = matches!(share.password_mode, PasswordMode::Custom(_));

        self.streams.insert(
            share.stream_id.clone(),
            DiscoveredChannelStream {
                stream_id: share.stream_id.clone(),
                room_id: share.room_id.clone(),
                channel_id: share.channel_id,
                publisher_session: self.own_session,
                publisher_name,
                label: share.label.clone(),
                quality_summary: share.quality_summary.clone(),
                has_audio: share.has_audio,
                password_protected,
                unlocked: true,
                password_mode: Some(share.password_mode.clone()),
                subscribed: false,
                local_owned: true,
                invite_url: build_safe_invite_url(share),
                audio_gain_millis: 1000,
                audio_muted: false,
            },
        );
    }

    pub(super) fn resolve_message_channel(&self, msg: &SanitizedTextMessage) -> Option<u32> {
        if !msg.target.channels.is_empty() {
            if let Some(sender_ch) = msg
                .actor_session
                .and_then(|s| self.users.get(&s))
                .map(|u| u.channel_id)
                && msg.target.channels.contains(&sender_ch)
            {
                return Some(sender_ch);
            }
            return msg.target.channels.first().copied();
        }
        if !msg.target.trees.is_empty() {
            return msg
                .actor_session
                .and_then(|s| self.users.get(&s))
                .map(|u| u.channel_id);
        }
        None
    }

    pub(super) fn apply_start_link(
        &mut self,
        msg: &SanitizedTextMessage,
        channel_id: u32,
        link: ParsedVdoLink,
        changed_channels: &mut BTreeSet<u32>,
    ) {
        if let Some(existing) = self.streams.get(&link.stream_id) {
            if existing.local_owned
                && self.own_session.is_some()
                && msg.actor_session != self.own_session
            {
                return;
            }
            if existing.publisher_session.is_some()
                && msg.actor_session != existing.publisher_session
            {
                return;
            }
        }

        if let Some(PasswordMode::Custom(ref pw)) = link.password_mode {
            self.passwords.insert(link.stream_id.clone(), pw.clone());
        }
        let unlocked = if link.password_protected {
            link.unlocked || self.passwords.contains_key(&link.stream_id)
        } else {
            true
        };
        let local_owned = self
            .local_share
            .as_ref()
            .is_some_and(|s| s.stream_id == link.stream_id)
            || (self.own_session.is_some() && msg.actor_session == self.own_session);
        let publisher_name = msg
            .actor_session
            .and_then(|s| self.users.get(&s).map(|u| u.name.clone()));

        let prev = self.streams.get(&link.stream_id);
        if let Some(old) = prev
            && old.channel_id != channel_id
        {
            changed_channels.insert(old.channel_id);
        }
        let subscribed = prev.is_some_and(|p| p.subscribed);
        let audio_gain_millis = prev.map_or(1000, |p| p.audio_gain_millis);
        let audio_muted = prev.is_some_and(|p| p.audio_muted);

        self.streams.insert(
            link.stream_id.clone(),
            DiscoveredChannelStream {
                stream_id: link.stream_id,
                room_id: link.room_id,
                channel_id,
                publisher_session: msg.actor_session,
                publisher_name,
                label: link.label,
                quality_summary: link.quality_summary,
                has_audio: link.has_audio,
                password_protected: link.password_protected,
                unlocked,
                password_mode: link.password_mode,
                subscribed,
                local_owned,
                invite_url: link.invite_url,
                audio_gain_millis,
                audio_muted,
            },
        );
        changed_channels.insert(channel_id);
    }

    pub(super) fn apply_stop_link(
        &mut self,
        msg: &SanitizedTextMessage,
        stream_id: &str,
        actions: &mut Vec<LifecycleAction>,
        changed_channels: &mut BTreeSet<u32>,
    ) {
        let Some(entry) = self.streams.get(stream_id) else {
            return;
        };
        if entry.publisher_session.is_none() || entry.publisher_session != msg.actor_session {
            return;
        }
        let removed = self.streams.remove(stream_id).expect("checked above");
        changed_channels.insert(removed.channel_id);
        if removed.subscribed {
            actions.push(LifecycleAction::UnsubscribeStream(removed.stream_id));
        }
    }
}

fn build_safe_invite_url(share: &LocalShareConfig) -> String {
    let mut url = format!("https://vdo.ninja/?view={}", share.stream_id);
    if let Some(room) = &share.room_id {
        url.push_str("&room=");
        url.push_str(room.as_str());
    }
    match &share.password_mode {
        PasswordMode::Disabled => url.push_str("&password=false"),
        PasswordMode::Custom(pw) if share.include_password_in_invite => {
            let encoded = sanitize_password(pw);
            if !encoded.is_empty() {
                url.push_str("&password=");
                url.push_str(&encoded);
            }
        }
        PasswordMode::Default | PasswordMode::Custom(_) => {}
    }
    url
}
