//! Persisted UI sound effect preferences and event cue identifiers.

use serde::{Deserialize, Serialize};

use crate::error::{EmumbleError, Result};

/// Default loudness for UI sound effects (70%).
pub const DEFAULT_SOUND_VOLUME_MILLIS: u16 = 700;
/// Lower bound for persisted sound effect volume.
pub const MIN_SOUND_VOLUME_MILLIS: u16 = 0;
/// Upper bound for persisted sound effect volume (200%).
pub const MAX_SOUND_VOLUME_MILLIS: u16 = 2_000;
/// Step applied by Settings volume controls.
pub const SOUND_VOLUME_STEP_MILLIS: u16 = 50;

/// Short UI earcons triggered by connection, voice, and participant actions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SoundEffect {
    Connect,
    Disconnect,
    Mute,
    Deafen,
    UserJoin,
    UserLeave,
}

impl SoundEffect {
    pub const ALL: [Self; 6] = [
        Self::Connect,
        Self::Disconnect,
        Self::Mute,
        Self::Deafen,
        Self::UserJoin,
        Self::UserLeave,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Connect => "connect",
            Self::Disconnect => "disconnect",
            Self::Mute => "mute",
            Self::Deafen => "deafen",
            Self::UserJoin => "user-join",
            Self::UserLeave => "user-leave",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Connect => "Connect",
            Self::Disconnect => "Disconnect",
            Self::Mute => "Mute",
            Self::Deafen => "Deafen",
            Self::UserJoin => "Other user joins channel",
            Self::UserLeave => "Other user disconnects",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::Connect => "Play an ascending chime when connecting to a server.",
            Self::Disconnect => "Play a descending chime when disconnecting.",
            Self::Mute => "Play a short blip when toggling self-mute.",
            Self::Deafen => "Play a low double tone when toggling self-deafen.",
            Self::UserJoin => "Play a soft chirp when another user joins or changes channel.",
            Self::UserLeave => "Play a soft tone when another user disconnects.",
        }
    }
}

/// Persisted sound effect enable flags and playback loudness.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SoundSettings {
    pub enabled: bool,
    pub volume_millis: u16,
    pub connect: bool,
    pub disconnect: bool,
    pub mute: bool,
    pub deafen: bool,
    pub user_join: bool,
    pub user_leave: bool,
}

impl Default for SoundSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            volume_millis: DEFAULT_SOUND_VOLUME_MILLIS,
            connect: true,
            disconnect: true,
            mute: true,
            deafen: true,
            user_join: true,
            user_leave: true,
        }
    }
}

impl SoundSettings {
    /// Validates the persisted loudness range.
    pub fn validate(&self) -> Result<()> {
        if self.volume_millis > MAX_SOUND_VOLUME_MILLIS {
            return Err(EmumbleError::validation(format!(
                "sound volume_millis must be <= {MAX_SOUND_VOLUME_MILLIS}, got {}",
                self.volume_millis
            )));
        }
        Ok(())
    }

    /// Returns whether `effect` should play under the master and per-sound toggles.
    pub fn effect_enabled(&self, effect: SoundEffect) -> bool {
        if !self.enabled {
            return false;
        }
        match effect {
            SoundEffect::Connect => self.connect,
            SoundEffect::Disconnect => self.disconnect,
            SoundEffect::Mute => self.mute,
            SoundEffect::Deafen => self.deafen,
            SoundEffect::UserJoin => self.user_join,
            SoundEffect::UserLeave => self.user_leave,
        }
    }

    /// Returns the individual toggle bound to `effect`, ignoring the master switch.
    pub fn effect_toggle(&self, effect: SoundEffect) -> bool {
        match effect {
            SoundEffect::Connect => self.connect,
            SoundEffect::Disconnect => self.disconnect,
            SoundEffect::Mute => self.mute,
            SoundEffect::Deafen => self.deafen,
            SoundEffect::UserJoin => self.user_join,
            SoundEffect::UserLeave => self.user_leave,
        }
    }

    /// Mutable access to the toggle bound to `effect`.
    pub fn effect_toggle_mut(&mut self, effect: SoundEffect) -> &mut bool {
        match effect {
            SoundEffect::Connect => &mut self.connect,
            SoundEffect::Disconnect => &mut self.disconnect,
            SoundEffect::Mute => &mut self.mute,
            SoundEffect::Deafen => &mut self.deafen,
            SoundEffect::UserJoin => &mut self.user_join,
            SoundEffect::UserLeave => &mut self.user_leave,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_partial_serde_and_validation() {
        let def = SoundSettings::default();
        assert!(def.enabled);
        assert_eq!(def.volume_millis, DEFAULT_SOUND_VOLUME_MILLIS);
        for effect in SoundEffect::ALL {
            assert!(def.effect_enabled(effect), "{effect:?} default enabled");
        }
        def.validate().expect("default valid");

        let partial: SoundSettings =
            toml::from_str("enabled = false\nmute = false\n").expect("partial sounds");
        assert!(!partial.enabled);
        assert!(!partial.mute);
        assert!(partial.deafen);
        assert_eq!(partial.volume_millis, DEFAULT_SOUND_VOLUME_MILLIS);
        assert!(!partial.effect_enabled(SoundEffect::Connect));
        assert!(!partial.effect_enabled(SoundEffect::Mute));

        let toml_text = toml::to_string_pretty(&def).expect("toml ser");
        assert_eq!(
            toml::from_str::<SoundSettings>(&toml_text).expect("toml de"),
            def
        );

        let mut individual = SoundSettings::default();
        *individual.effect_toggle_mut(SoundEffect::UserLeave) = false;
        assert!(!individual.user_leave);
        assert!(!individual.effect_enabled(SoundEffect::UserLeave));
        assert!(individual.effect_enabled(SoundEffect::UserJoin));

        let invalid = SoundSettings {
            volume_millis: MAX_SOUND_VOLUME_MILLIS + 1,
            ..SoundSettings::default()
        };
        assert!(invalid.validate().is_err());
    }
}
