//! Local channel-switch policy and stream removal helpers for [`ChannelStreamLifecycle`].

use std::collections::BTreeSet;

use emumble_core::events::VdoChannelSwitchPolicy;

use super::ChannelStreamLifecycle;
use crate::discovery::markup::{format_announcement, format_stop_announcement};
use crate::discovery::{AnnouncementInput, LifecycleAction, LocalShareConfig};
use crate::traits::VdoRoomId;

impl ChannelStreamLifecycle {
    pub(super) fn handle_local_channel_switch(
        &mut self,
        old_ch: u32,
        new_ch: u32,
    ) -> Vec<LifecycleAction> {
        let mut actions = Vec::new();
        let mut changed_channels = BTreeSet::new();

        for stream in self.streams.values_mut() {
            if stream.channel_id == old_ch && !stream.local_owned && stream.subscribed {
                stream.subscribed = false;
                actions.push(LifecycleAction::UnsubscribeStream(stream.stream_id.clone()));
                changed_channels.insert(old_ch);
            }
        }

        if let Some(share) = self.local_share.take() {
            changed_channels.insert(old_ch);
            if let Ok(stop_body) = format_stop_announcement(
                &share.stream_id,
                share.room_id.as_ref().map(VdoRoomId::as_str),
                &share.label,
                &self.server_config,
            ) {
                actions.push(LifecycleAction::SendChannelMessage {
                    channel_id: old_ch,
                    body: stop_body,
                });
            }
            self.apply_switch_policy(share, new_ch, &mut actions, &mut changed_channels);
        }

        if !changed_channels.is_empty() {
            actions.push(LifecycleAction::EmitDiscoveredChannels(
                changed_channels.into_iter().collect(),
            ));
        }
        actions
    }

    fn apply_switch_policy(
        &mut self,
        mut share: LocalShareConfig,
        new_ch: u32,
        actions: &mut Vec<LifecycleAction>,
        changed_channels: &mut BTreeSet<u32>,
    ) {
        if share.channel_switch_policy == VdoChannelSwitchPolicy::TearDown {
            self.streams.remove(&share.stream_id);
            actions.push(LifecycleAction::StopLocalShare {
                stream_id: share.stream_id,
            });
            return;
        }
        share.channel_id = new_ch;
        let input = AnnouncementInput {
            stream_id: &share.stream_id,
            room_id: share.room_id.as_ref().map(VdoRoomId::as_str),
            label: &share.label,
            quality_summary: &share.quality_summary,
            has_audio: share.has_audio,
            password_mode: &share.password_mode,
            include_password_in_invite: share.include_password_in_invite,
        };
        if let Ok(start_body) = format_announcement(&input, &self.server_config) {
            if let Some(entry) = self.streams.get_mut(&share.stream_id) {
                entry.channel_id = new_ch;
            }
            changed_channels.insert(new_ch);
            actions.push(LifecycleAction::SendChannelMessage {
                channel_id: new_ch,
                body: start_body,
            });
            self.local_share = Some(share);
        } else {
            self.streams.remove(&share.stream_id);
            actions.push(LifecycleAction::StopLocalShare {
                stream_id: share.stream_id,
            });
        }
    }

    pub(super) fn remove_stream_ids(&mut self, ids: &[String]) -> Vec<LifecycleAction> {
        let mut actions = Vec::new();
        let mut changed_channels = BTreeSet::new();
        for id in ids {
            if let Some(removed) = self.streams.remove(id) {
                changed_channels.insert(removed.channel_id);
                if removed.subscribed && !removed.local_owned {
                    actions.push(LifecycleAction::UnsubscribeStream(removed.stream_id));
                }
            }
        }
        if !changed_channels.is_empty() {
            actions.push(LifecycleAction::EmitDiscoveredChannels(
                changed_channels.into_iter().collect(),
            ));
        }
        actions
    }
}
