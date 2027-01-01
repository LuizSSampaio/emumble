//! Welcome page explaining what the setup wizard configures.

use rune::tok::{self, type_};
use rune::{El, col, el, row, text};

use crate::state::theme;
use crate::state::view::modals::settings::controls::space;

use super::{body, heading, section};

pub(super) fn render() -> El {
    let t = theme::current_theme();
    let accent = theme::current_accent(4);
    let items = [
        (
            "Microphone & speakers",
            "Choose your input and output devices, check the live microphone level, play a test tone, and set output volume.",
        ),
        (
            "Voice mode",
            "Pick push-to-talk, voice activity, or continuous transmission and bind a push-to-talk hotkey if you need one.",
        ),
        (
            "Echo & noise processing",
            "Decide whether to use echo cancellation, noise suppression, and automatic gain control.",
        ),
        (
            "Voice quality",
            "Select an Opus bitrate and variable bitrate for a balance of quality and bandwidth.",
        ),
    ];
    let mut list = col()
        .key("setup-wizard-welcome-steps")
        .w_full()
        .gap(space(tok::space::S2));
    for (idx, (title, description)) in items.iter().enumerate() {
        list = list.child(
            row()
                .key(format!("setup-wizard-welcome-step-{idx}"))
                .w_full()
                .gap(space(tok::space::S2))
                .items_center()
                .child(el().size(8.0, 8.0).radius(4.0).fill(accent))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text((*title).to_owned())
                                .key(format!("setup-wizard-welcome-step-{idx}-title"))
                                .font(type_::LABEL)
                                .color(t.text),
                        )
                        .child(
                            text((*description).to_owned())
                                .key(format!("setup-wizard-welcome-step-{idx}-description"))
                                .font(type_::LABEL)
                                .color(t.text_secondary)
                                .wrap_anywhere(),
                        ),
                ),
        );
    }
    body("welcome")
        .child(heading(
            "welcome",
            "Welcome to emumble",
            "Let's configure the basics so you can connect and talk comfortably. This takes about a minute, and everything can be changed later in Settings.",
        ))
        .child(section(
            "setup-wizard-welcome-section",
            "What you'll configure",
            vec![list],
        ))
}
