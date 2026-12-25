use super::ConfigStore;
use crate::config::{UserLocalOverride, UserOverridesStore};
use crate::error::Result;
use crate::ids::UserOverrideKey;

// -----------------------------------------------------------------------
// Per-User Local Overrides (F16)
// -----------------------------------------------------------------------

impl ConfigStore {
    pub fn user_overrides(&self) -> &UserOverridesStore {
        &self.user_overrides
    }

    pub fn user_override(&self, key: &UserOverrideKey) -> Option<&UserLocalOverride> {
        self.user_overrides.get(key)
    }

    pub fn effective_user_override(&self, key: &UserOverrideKey) -> (f32, bool) {
        self.user_overrides.effective(key)
    }

    pub fn set_user_override(
        &mut self,
        key: UserOverrideKey,
        entry: UserLocalOverride,
    ) -> Result<()> {
        self.user_overrides.set(key, entry)
    }

    pub fn set_user_override_values(
        &mut self,
        key: UserOverrideKey,
        volume: f32,
        muted: bool,
    ) -> Result<()> {
        self.user_overrides.set_values(key, volume, muted)
    }

    pub fn reset_user_override(&mut self, key: &UserOverrideKey) -> Option<UserLocalOverride> {
        self.user_overrides.reset(key)
    }

    pub fn remove_user_override(&mut self, key: &UserOverrideKey) -> Option<UserLocalOverride> {
        self.user_overrides.remove(key)
    }
}
