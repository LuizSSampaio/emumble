//! Mumble user/peer/disconnect lifecycle event handlers for [`ChannelStreamLifecycle`].

use std::collections::BTreeSet;

use emumble_core::events::MumbleUser;

use super::ChannelStreamLifecycle;
use crate::discovery::LifecycleAction;

impl ChannelStreamLifecycle {
    /// Processes a Mumble `UserState` update, handling local channel switches and sharer moves.
    pub fn handle_user_updated(&mut self, user: &MumbleUser) -> Vec<LifecycleAction> {
        self.users.insert(user.session, user.clone());
        if Some(user.session) == self.own_session {
            let old_ch = self.active_channel_id;
            self.active_channel_id = Some(user.channel_id);
            if let Some(old) = old_ch
                && old != user.channel_id
            {
                return self.handle_local_channel_switch(old, user.channel_id);
            }
            return Vec::new();
        }

        let moved_ids: Vec<String> = self
            .streams
            .iter()
            .filter(|(_, s)| {
                !s.local_owned
                    && s.publisher_session == Some(user.session)
                    && s.channel_id != user.channel_id
            })
            .map(|(id, _)| id.clone())
            .collect();
        self.remove_stream_ids(&moved_ids)
    }

    /// Prunes all remote streams published by a disconnected/removed Mumble user.
    pub fn handle_user_removed(&mut self, session: u32) -> Vec<LifecycleAction> {
        self.users.remove(&session);
        if Some(session) == self.own_session {
            return self.handle_mumble_disconnected();
        }
        let ids: Vec<String> = self
            .streams
            .iter()
            .filter(|(_, s)| !s.local_owned && s.publisher_session == Some(session))
            .map(|(id, _)| id.clone())
            .collect();
        self.remove_stream_ids(&ids)
    }

    /// Prunes a remote stream when its WebRTC peer closes (`bye` or ICE failure).
    pub fn handle_peer_closed(&mut self, stream_id: &str) -> Vec<LifecycleAction> {
        if self.streams.get(stream_id).is_some_and(|s| !s.local_owned) {
            return self.remove_stream_ids(&[stream_id.to_owned()]);
        }
        Vec::new()
    }

    /// Clears all discovered streams, subscriptions, cached secrets, and local share on disconnect.
    pub fn handle_mumble_disconnected(&mut self) -> Vec<LifecycleAction> {
        self.own_session = None;
        self.active_channel_id = None;
        self.users.clear();
        self.passwords.clear();

        let mut actions = Vec::new();
        let mut changed_channels = BTreeSet::new();
        for stream in self.streams.values() {
            changed_channels.insert(stream.channel_id);
            if stream.subscribed && !stream.local_owned {
                actions.push(LifecycleAction::UnsubscribeStream(stream.stream_id.clone()));
            }
        }
        if let Some(share) = self.local_share.take() {
            changed_channels.insert(share.channel_id);
            actions.push(LifecycleAction::StopLocalShare {
                stream_id: share.stream_id,
            });
        }
        self.streams.clear();
        if !changed_channels.is_empty() {
            actions.push(LifecycleAction::EmitDiscoveredChannels(
                changed_channels.into_iter().collect(),
            ));
        }
        actions
    }
}
