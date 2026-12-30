//! Subscription credential resolution and per-stream audio controls.

use std::fmt;

use emumble_core::error::EmumbleError;

use super::ChannelStreamLifecycle;
use crate::discovery::LifecycleAction;
use crate::protocol::sanitize::PasswordMode;
use crate::traits::{VdoError, VdoRoomId};

/// Outcome of resolving credentials before subscribing to a discovered stream.
#[derive(Clone, PartialEq, Eq)]
pub enum SubscribeResolution {
    Ready {
        stream_id: String,
        room_id: Option<VdoRoomId>,
        password_mode: PasswordMode,
    },
    PasswordRequired {
        stream_id: String,
    },
}

impl fmt::Debug for SubscribeResolution {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ready {
                stream_id,
                room_id,
                password_mode,
            } => f
                .debug_struct("Ready")
                .field("stream_id", stream_id)
                .field("room_id", room_id)
                .field("password_mode", password_mode)
                .finish(),
            Self::PasswordRequired { stream_id } => f
                .debug_struct("PasswordRequired")
                .field("stream_id", stream_id)
                .finish(),
        }
    }
}

impl ChannelStreamLifecycle {
    /// Resolves password mode for subscribing to `stream_id`, caching supplied secrets.
    pub fn request_subscribe(
        &mut self,
        stream_id: &str,
        supplied_password: Option<&str>,
        no_password: bool,
    ) -> Result<(SubscribeResolution, Vec<LifecycleAction>), EmumbleError> {
        let mode = PasswordMode::from_parts(supplied_password, no_password)?;
        let Some(entry) = self.streams.get(stream_id).cloned() else {
            return Err(VdoError::StreamNotFound(stream_id.to_owned()).into());
        };
        let ready = |password_mode| {
            (
                SubscribeResolution::Ready {
                    stream_id: stream_id.to_owned(),
                    room_id: entry.room_id.clone(),
                    password_mode,
                },
                Vec::new(),
            )
        };
        if let PasswordMode::Custom(ref pw) = mode {
            self.passwords.insert(stream_id.to_owned(), pw.clone());
            return Ok(ready(mode));
        }
        if let Some(cached) = self.passwords.get(stream_id) {
            return Ok(ready(PasswordMode::Custom(cached.clone())));
        }
        if entry.password_protected && !entry.unlocked {
            return Ok((
                SubscribeResolution::PasswordRequired {
                    stream_id: stream_id.to_owned(),
                },
                vec![LifecycleAction::RequestPassword(stream_id.to_owned())],
            ));
        }
        let fallback = if no_password {
            PasswordMode::Disabled
        } else {
            PasswordMode::Default
        };
        Ok(ready(entry.password_mode.unwrap_or(fallback)))
    }

    /// Updates subscription status and marks password-protected streams unlocked once active.
    pub fn mark_subscribed(&mut self, stream_id: &str, subscribed: bool) -> Vec<LifecycleAction> {
        let Some(entry) = self.streams.get_mut(stream_id) else {
            return Vec::new();
        };
        entry.subscribed = subscribed;
        if subscribed && entry.password_protected && self.passwords.contains_key(stream_id) {
            entry.unlocked = true;
        }
        channel_update(entry.channel_id)
    }

    /// Clears cached credentials and prompts for a new password after decryption/auth failure.
    pub fn handle_password_failed(&mut self, stream_id: &str) -> Vec<LifecycleAction> {
        self.passwords.remove(stream_id);
        let mut actions = vec![LifecycleAction::RequestPassword(stream_id.to_owned())];
        if let Some(entry) = self.streams.get_mut(stream_id) {
            entry.subscribed = false;
            entry.unlocked = false;
            actions.extend(channel_update(entry.channel_id));
        }
        actions
    }

    /// Updates per-stream auxiliary audio gain in milligain (`0..=2000`).
    pub fn set_stream_gain_millis(
        &mut self,
        stream_id: &str,
        gain_millis: u16,
    ) -> Vec<LifecycleAction> {
        let Some(entry) = self.streams.get_mut(stream_id) else {
            return Vec::new();
        };
        entry.audio_gain_millis = gain_millis;
        channel_update(entry.channel_id)
    }

    /// Updates per-stream auxiliary audio mute flag.
    pub fn set_stream_muted(&mut self, stream_id: &str, muted: bool) -> Vec<LifecycleAction> {
        let Some(entry) = self.streams.get_mut(stream_id) else {
            return Vec::new();
        };
        entry.audio_muted = muted;
        channel_update(entry.channel_id)
    }
}

fn channel_update(channel_id: u32) -> Vec<LifecycleAction> {
    vec![LifecycleAction::EmitDiscoveredChannels(vec![channel_id])]
}
