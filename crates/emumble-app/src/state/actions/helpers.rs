//! Internal helper methods for UI action dispatch.

use emumble_core::{BackendCommand, UserKey};

use super::super::AppState;
use super::super::models::UiEffect;

impl AppState {
    pub fn take_pending_commands(&mut self) -> Vec<BackendCommand> {
        std::mem::take(&mut self.pending_commands)
    }

    pub fn take_pending_effects(&mut self) -> Vec<UiEffect> {
        std::mem::take(&mut self.pending_effects)
    }

    pub(in crate::state) fn queue_command(&mut self, cmd: BackendCommand) {
        self.pending_commands.push(cmd);
    }

    pub(super) fn queue_effect(&mut self, effect: UiEffect) {
        self.pending_effects.push(effect);
    }

    pub(super) fn user_key_for(&self, session: u32) -> UserKey {
        self.users
            .get(&session)
            .and_then(|user| {
                user.cert_hash
                    .as_deref()
                    .and_then(|hash| UserKey::cert_hash(hash).ok())
                    .or_else(|| UserKey::name(&user.name).ok())
            })
            .unwrap_or_else(|| UserKey::name(format!("session-{session}")).unwrap())
    }
}
