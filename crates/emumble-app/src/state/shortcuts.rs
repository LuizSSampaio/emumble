//! Keyboard shortcut parsing, capture formatting, and UI action matching.

use emumble_core::config::UiSettings;
use rune::{Key, KeyEvent, KeyModifierState, KeyPlatform, Mods, PhysicalKeyCode, Shortcut};

use super::UiAction;

fn key_token(ev: &KeyEvent) -> Option<String> {
    let token = match &ev.key {
        Key::Text(text) if text == " " => "space".to_owned(),
        Key::Text(text) if text.chars().count() == 1 => text.clone(),
        Key::Text(_) => return None,
        Key::Command(ch) => ch.to_string(),
        Key::Enter => "enter".to_owned(),
        Key::Tab => "tab".to_owned(),
        Key::Backspace => "backspace".to_owned(),
        Key::Delete => "delete".to_owned(),
        Key::Insert => "insert".to_owned(),
        Key::Left => "left".to_owned(),
        Key::Right => "right".to_owned(),
        Key::Up => "up".to_owned(),
        Key::Down => "down".to_owned(),
        Key::Home => "home".to_owned(),
        Key::End => "end".to_owned(),
        Key::PageUp => "pageup".to_owned(),
        Key::PageDown => "pagedown".to_owned(),
        Key::Escape => "escape".to_owned(),
        Key::Function(n) => format!("f{n}"),
        Key::Modifier { .. } => return None,
        _ => return None,
    };
    Some(token)
}

fn modifier_tokens(mods: Mods) -> Vec<String> {
    let mut parts = Vec::new();
    if mods.ctrl {
        parts.push("Ctrl".to_owned());
    }
    if mods.alt {
        parts.push("Alt".to_owned());
    }
    if mods.shift {
        parts.push("Shift".to_owned());
    }
    if mods.logo {
        parts.push("Super".to_owned());
    }
    parts
}

/// Formats a key event as a Rune-parseable shortcut string, or `None` for modifier-only events.
pub fn shortcut_from_key_event(ev: &KeyEvent) -> Option<String> {
    let key = key_token(ev)?;
    let mut parts = modifier_tokens(ev.mods);
    parts.push(key);
    let raw = parts.join("+");
    raw.parse::<Shortcut>().ok()?;
    Some(raw)
}

/// Returns whether `raw` matches `ev` under the supplied keyboard context.
pub fn shortcut_matches(
    raw: &str,
    ev: &KeyEvent,
    base: Option<char>,
    physical: Option<PhysicalKeyCode>,
    ext: Option<KeyModifierState>,
    platform: KeyPlatform,
) -> bool {
    let Ok(shortcut) = raw.trim().parse::<Shortcut>() else {
        return false;
    };
    let chord = shortcut.to_chord();
    chord.matches_with(ev, base, physical, ext, platform)
}

/// Matches a key event against configured mute/deafen shortcuts in [`UiSettings`].
pub fn ui_shortcut_action(
    settings: &UiSettings,
    ev: &KeyEvent,
    base: Option<char>,
    physical: Option<PhysicalKeyCode>,
    ext: Option<KeyModifierState>,
    platform: KeyPlatform,
) -> Option<UiAction> {
    if let Some(shortcut) = settings.mute_shortcut.as_deref()
        && shortcut_matches(shortcut, ev, base, physical, ext, platform)
    {
        return Some(UiAction::ToggleSelfMute);
    }
    if let Some(shortcut) = settings.deafen_shortcut.as_deref()
        && shortcut_matches(shortcut, ev, base, physical, ext, platform)
    {
        return Some(UiAction::ToggleSelfDeaf);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(key: Key, mods: Mods) -> KeyEvent {
        KeyEvent { key, mods }
    }

    #[test]
    fn formats_captured_shortcuts_and_rejects_modifier_only_events() {
        let text = ev(
            Key::Text("P".to_owned()),
            Mods {
                ctrl: true,
                alt: false,
                shift: true,
                cmd: true,
                logo: false,
            },
        );
        assert_eq!(
            shortcut_from_key_event(&text).as_deref(),
            Some("Ctrl+Shift+P")
        );
        let function = ev(Key::Function(7), Mods::NONE);
        assert_eq!(shortcut_from_key_event(&function).as_deref(), Some("f7"));
        let modifier_only = ev(
            Key::Modifier {
                modifier: rune::Modifier::ControlLeft,
                pressed: true,
            },
            Mods::CTRL,
        );
        assert_eq!(shortcut_from_key_event(&modifier_only), None);
    }

    #[test]
    fn matches_configured_mute_and_deafen_shortcuts() {
        let mut settings = UiSettings {
            mute_shortcut: Some("Ctrl+M".to_owned()),
            deafen_shortcut: Some("Ctrl+D".to_owned()),
            ..UiSettings::default()
        };
        let mute = ev(Key::Text("m".to_owned()), Mods::CTRL);
        assert_eq!(
            ui_shortcut_action(&settings, &mute, Some('m'), None, None, KeyPlatform::Linux),
            Some(UiAction::ToggleSelfMute)
        );
        let deafen = ev(Key::Text("d".to_owned()), Mods::CTRL);
        assert_eq!(
            ui_shortcut_action(
                &settings,
                &deafen,
                Some('d'),
                None,
                None,
                KeyPlatform::Linux
            ),
            Some(UiAction::ToggleSelfDeaf)
        );
        let unrelated = ev(Key::Text("x".to_owned()), Mods::CTRL);
        assert_eq!(
            ui_shortcut_action(
                &settings,
                &unrelated,
                Some('x'),
                None,
                None,
                KeyPlatform::Linux
            ),
            None
        );
        settings.mute_shortcut = Some("not a shortcut".to_owned());
        assert!(!shortcut_matches(
            "not a shortcut",
            &mute,
            Some('m'),
            None,
            None,
            KeyPlatform::Linux
        ));
    }
}
