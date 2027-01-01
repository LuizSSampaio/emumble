//! Voice activation mode and push-to-talk / voice activity page for the wizard.

use emumble_core::AppSettingsSnapshot;
use emumble_core::config::TransmissionMode;
use rune::tok::{self, type_};
use rune::{El, col, icon, row, text};

use crate::state::view::icons;
use crate::state::view::modals::settings::controls::{
    choice_button_enabled, secondary_button, secondary_button_enabled, space, value_text,
};
use crate::state::{AppState, UiAction, theme};

use super::{body, heading, section, setting_row};

pub(super) fn render(s: &AppState) -> El {
    let mut page = body("voice");
    page = page.child(heading(
        "voice",
        "Choose how you talk",
        "Pick how emumble decides when your microphone transmits. You can switch modes at any time in Settings.",
    ));
    page = page.child(section(
        "setup-wizard-voice-mode-section",
        "Activation mode",
        vec![mode_cards(&s.setup_wizard.draft)],
    ));
    page = match s.setup_wizard.draft.audio.transmission_mode {
        TransmissionMode::PushToTalk => page.child(ptt_section(s)),
        TransmissionMode::Vad => page.child(vad_section(s)),
        TransmissionMode::Continuous => page.child(continuous_section()),
    };
    page
}

fn mode_cards(draft: &AppSettingsSnapshot) -> El {
    col()
        .key("setup-wizard-voice-modes")
        .w_full()
        .gap(space(tok::space::S2))
        .child(mode_card(
            draft,
            TransmissionMode::PushToTalk,
            "ptt",
            "Push-to-Talk",
            "Hold a key while you speak. Best for noisy rooms or when you want precise control.",
        ))
        .child(mode_card(
            draft,
            TransmissionMode::Vad,
            "vad",
            "Voice Activity",
            "emumble opens the microphone automatically when it hears your voice above a threshold.",
        ))
        .child(mode_card(
            draft,
            TransmissionMode::Continuous,
            "continuous",
            "Continuous",
            "Your microphone stays open while connected. Use mute when you need to pause.",
        ))
}

fn mode_card(
    draft: &AppSettingsSnapshot,
    mode: TransmissionMode,
    key: &str,
    title: &str,
    description: &str,
) -> El {
    let t = theme::current_theme();
    let accent = theme::current_accent(4);
    let selected = draft.audio.transmission_mode == mode;
    let mut next = draft.clone();
    next.audio.transmission_mode = mode;
    let mut card = row()
        .key(format!("setup-wizard-mode-{key}"))
        .role("radio")
        .label(format!("{title}. {description}"))
        .checked(selected)
        .focusable(true)
        .w_full()
        .gap(space(tok::space::S2))
        .items_center()
        .padding(space(tok::space::S2))
        .radius(tok::radius::SM)
        .fill(if selected {
            accent.alpha(0.14)
        } else {
            t.control_track
        })
        .border(1.0, if selected { accent } else { t.card_border })
        .hover(t.hover)
        .press(t.press)
        .on_press(move |s: &mut AppState| {
            s.dispatch(UiAction::UpdateSetupWizardDraft(Box::new(next.clone())));
        })
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(title.to_owned())
                        .key(format!("setup-wizard-mode-{key}-title"))
                        .font(type_::LABEL)
                        .color(t.text),
                )
                .child(
                    text(description.to_owned())
                        .key(format!("setup-wizard-mode-{key}-description"))
                        .font(type_::LABEL)
                        .color(t.text_secondary)
                        .wrap_anywhere(),
                ),
        );
    if selected {
        card = card.child(
            icon(&icons::CHECK, 14.0)
                .key(format!("setup-wizard-mode-{key}-check"))
                .color(accent),
        );
    }
    card
}

fn ptt_section(s: &AppState) -> El {
    let draft = &s.setup_wizard.draft;
    let active = s.setup_wizard.ptt_capture_active;
    let summary = if active {
        "Recording shortcut… press your push-to-talk key (Esc cancels)".to_owned()
    } else {
        match &draft.audio.ptt_shortcut {
            Some(shortcut) => format!("Hotkey: {shortcut}"),
            None => "Hotkey: not bound".to_owned(),
        }
    };
    let controls = row()
        .key("setup-wizard-ptt-controls")
        .gap(space(tok::space::S1))
        .items_center()
        .child(secondary_button(
            "setup-wizard-ptt-record",
            if active {
                "Cancel recording"
            } else {
                "Record hotkey"
            },
            UiAction::ToggleSetupWizardPttCapture,
        ))
        .child(secondary_button_enabled(
            "setup-wizard-ptt-unbind",
            "Unbind",
            UiAction::CompleteSetupWizardPttCapture(String::new()),
            draft.audio.ptt_shortcut.is_some(),
        ));
    section(
        "setup-wizard-ptt-section",
        "Push-to-Talk",
        vec![setting_row(
            "setup-wizard-ptt-hotkey",
            "PTT hotkey",
            &summary,
            controls,
        )],
    )
}

fn vad_section(s: &AppState) -> El {
    let draft = &s.setup_wizard.draft;
    let lower = {
        let mut next = draft.clone();
        next.audio.vad_threshold_centi_db = draft
            .audio
            .vad_threshold_centi_db
            .saturating_sub(300)
            .max(-9600);
        next
    };
    let higher = {
        let mut next = draft.clone();
        next.audio.vad_threshold_centi_db =
            (draft.audio.vad_threshold_centi_db.saturating_add(300)).min(0);
        next
    };
    let controls = row()
        .key("setup-wizard-vad-controls")
        .gap(space(tok::space::S1))
        .items_center()
        .child(choice_button_enabled(
            "setup-wizard-vad-threshold-down",
            "−",
            false,
            UiAction::UpdateSetupWizardDraft(Box::new(lower)),
            draft.audio.vad_threshold_centi_db > -9_600,
        ))
        .child(value_text(
            "setup-wizard-vad-threshold-value",
            format!(
                "{:.1} dB",
                f32::from(draft.audio.vad_threshold_centi_db) / 100.0
            ),
        ))
        .child(choice_button_enabled(
            "setup-wizard-vad-threshold-up",
            "+",
            false,
            UiAction::UpdateSetupWizardDraft(Box::new(higher)),
            draft.audio.vad_threshold_centi_db < 0,
        ));
    section(
        "setup-wizard-vad-section",
        "Voice Activity",
        vec![setting_row(
            "setup-wizard-vad-threshold",
            "Voice activity threshold",
            &format!(
                "Transmit when your voice crosses this level. Live microphone: {:.1} dBFS.",
                s.audio_meter.input_dbfs()
            ),
            controls,
        )],
    )
}

fn continuous_section() -> El {
    let t = theme::current_theme();
    section(
        "setup-wizard-continuous-section",
        "Continuous",
        vec![setting_row(
            "setup-wizard-continuous-note",
            "Always-on microphone",
            "Your microphone stays open while connected. Use mute or a mute shortcut when you need to pause.",
            text("Always on").font(type_::LABEL).color(t.text_secondary),
        )],
    )
}
