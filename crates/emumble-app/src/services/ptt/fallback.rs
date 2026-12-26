//! In-window key capture, modifier, and focus-loss fallback for PTT.

use emumble_core::PttRegistrationStatusDto;
use rune::{
    ChordKey, ChordMod, Key, KeyEvent, KeyModifierState, KeyPlatform, Mods, PhysicalKeyCode,
};

use super::PttController;

impl PttController {
    /// Deterministic key-down handler usable directly from unit tests without a `Tx`.
    pub fn handle_key_event_down(
        &self,
        ev: &KeyEvent,
        base: Option<char>,
        physical: Option<PhysicalKeyCode>,
        ext: Option<KeyModifierState>,
        platform: KeyPlatform,
        text_focused: bool,
    ) -> bool {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if matches!(
            guard.status,
            PttRegistrationStatusDto::Active { global: true, .. }
        ) {
            return false;
        }
        let Some(shortcut) = &guard.parsed_shortcut else {
            return false;
        };
        if text_focused && shortcut.mods == 0 && matches!(ev.key, Key::Text(_)) {
            return false;
        }
        let chord = shortcut.to_chord();
        if !chord.matches_with(ev, base, physical, ext, platform) {
            return false;
        }
        if !guard.fallback_held {
            guard.fallback_held = true;
            let active = guard.global_held || guard.fallback_held;
            let _ = self.audio.set_ptt_active(active);
        }
        true
    }

    /// Deterministic key-up handler usable directly from unit tests without a `Tx`.
    pub fn handle_key_event_up(
        &self,
        ev: &KeyEvent,
        base: Option<char>,
        physical: Option<PhysicalKeyCode>,
        ext: Option<KeyModifierState>,
        platform: KeyPlatform,
    ) -> bool {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if !guard.fallback_held {
            return false;
        }
        let Some(shortcut) = &guard.parsed_shortcut else {
            guard.fallback_held = false;
            let _ = self.audio.set_ptt_active(guard.global_held);
            return false;
        };
        let chord = shortcut.to_chord();
        let exact_match = chord.matches_with(ev, base, physical, ext, platform);
        let key_only_match = key_matches_chord_key(ev, chord.key(), base, physical, platform);
        if exact_match || key_only_match {
            guard.fallback_held = false;
            let _ = self.audio.set_ptt_active(guard.global_held);
            return true;
        }
        false
    }

    /// Releases fallback PTT if a required modifier key was released before the main key.
    pub fn handle_modifiers(&self, mods: Mods) -> bool {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if !guard.fallback_held {
            return false;
        }
        let Some(shortcut) = &guard.parsed_shortcut else {
            guard.fallback_held = false;
            let _ = self.audio.set_ptt_active(guard.global_held);
            return true;
        };
        let required = shortcut.to_chord().mods_on(KeyPlatform::current());
        let missing_required = required.iter().any(|m| match m {
            ChordMod::Ctrl => !mods.ctrl,
            ChordMod::Alt => !mods.alt,
            ChordMod::Shift => !mods.shift,
            ChordMod::Super => !mods.logo,
            ChordMod::Primary => !mods.primary(),
            ChordMod::Hyper => false,
        });
        if missing_required {
            guard.fallback_held = false;
            let _ = self.audio.set_ptt_active(guard.global_held);
            return true;
        }
        false
    }

    /// Releases fallback PTT when the window loses focus so TX never latches.
    pub fn handle_focus_change(&self, focused: bool) -> bool {
        if focused {
            return false;
        }
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if !guard.fallback_held {
            return false;
        }
        guard.fallback_held = false;
        let _ = self.audio.set_ptt_active(guard.global_held);
        true
    }
}

fn key_matches_chord_key(
    ev: &KeyEvent,
    target: ChordKey,
    base: Option<char>,
    physical: Option<PhysicalKeyCode>,
    platform: KeyPlatform,
) -> bool {
    let bare = KeyEvent {
        key: ev.key.clone(),
        mods: Mods::NONE,
    };
    let chord = rune::Chord::new(target);
    chord.matches_with(&bare, base, physical, None, platform)
}
