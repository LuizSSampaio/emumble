//! Sound effect master volume and per-event toggles for the Settings popup.

use emumble_core::AppSettingsSnapshot;
use emumble_core::config::{MAX_SOUND_VOLUME_MILLIS, SOUND_VOLUME_STEP_MILLIS, SoundEffect};
use rune::tok::{self, type_};
use rune::{El, row, text};

use super::super::super::super::AppState;
use super::super::super::super::theme;
use super::controls::{Filter, section, setting_row, space, toggle_control, update_button_enabled};

pub(super) fn sections(s: &AppState, filter: &Filter) -> Vec<El> {
    let draft = s.settings_panel.draft.clone();
    section(
        "settings-sounds-section",
        "Sound Effects",
        rows(&draft, filter),
    )
    .into_iter()
    .collect()
}

fn rows(draft: &AppSettingsSnapshot, filter: &Filter) -> Vec<Option<El>> {
    let mut out = vec![master_row(draft, filter), volume_row(draft, filter)];
    for effect in SoundEffect::ALL {
        out.push(effect_row(draft, filter, effect));
    }
    out
}

fn master_row(draft: &AppSettingsSnapshot, filter: &Filter) -> Option<El> {
    let mut next = draft.clone();
    next.sounds.enabled = !draft.sounds.enabled;
    setting_row(
        "settings-ui-sounds-enabled",
        filter,
        "Enable sound effects",
        &format!(
            "Currently {}. Master switch for all UI sound effects.",
            if draft.sounds.enabled {
                "enabled"
            } else {
                "disabled"
            }
        ),
        &[
            "sounds",
            "sound effects",
            "enable",
            "master",
            "audio cue",
            "chime",
        ],
        toggle_control(
            "settings-ui-sounds-enabled-toggle",
            "Enable sound effects",
            draft.sounds.enabled,
            next,
        ),
    )
}

fn volume_row(draft: &AppSettingsSnapshot, filter: &Filter) -> Option<El> {
    let lower = {
        let mut next = draft.clone();
        next.sounds.volume_millis = draft
            .sounds
            .volume_millis
            .saturating_sub(SOUND_VOLUME_STEP_MILLIS);
        next
    };
    let higher = {
        let mut next = draft.clone();
        next.sounds.volume_millis = draft
            .sounds
            .volume_millis
            .saturating_add(SOUND_VOLUME_STEP_MILLIS)
            .min(MAX_SOUND_VOLUME_MILLIS);
        next
    };
    let t = theme::current_theme();
    setting_row(
        "settings-ui-sounds-volume",
        filter,
        "Sound effect volume",
        "Overall loudness for UI sound effects (0–200%).",
        &["volume", "loudness", "sounds", "effects", "gain", "level"],
        row()
            .key("settings-sounds-volume-controls")
            .gap(space(tok::space::S1))
            .items_center()
            .child(update_button_enabled(
                "settings-sounds-volume-down",
                "−",
                lower,
                draft.sounds.volume_millis > 0,
            ))
            .child(
                text(format!(
                    "{:.0}%",
                    f32::from(draft.sounds.volume_millis) / 10.0
                ))
                .key("settings-sounds-volume-value")
                .font(type_::MONO_CAPTION.mono())
                .color(t.text),
            )
            .child(update_button_enabled(
                "settings-sounds-volume-up",
                "+",
                higher,
                draft.sounds.volume_millis < MAX_SOUND_VOLUME_MILLIS,
            )),
    )
}

fn effect_row(draft: &AppSettingsSnapshot, filter: &Filter, effect: SoundEffect) -> Option<El> {
    let key = effect.key();
    let mut next = draft.clone();
    let toggle = next.sounds.effect_toggle_mut(effect);
    *toggle = !*toggle;
    let current = draft.sounds.effect_toggle(effect);
    let state = if !draft.sounds.enabled {
        "muted by master switch".to_owned()
    } else if current {
        "enabled".to_owned()
    } else {
        "disabled".to_owned()
    };
    setting_row(
        &format!("settings-ui-sound-{key}"),
        filter,
        effect.label(),
        &format!("Currently {state}. {}", effect.description()),
        &["sound", "effects", key, "toggle", "enable"],
        toggle_control(
            &format!("settings-ui-sound-{key}-toggle"),
            effect.label(),
            current,
            next,
        ),
    )
}
