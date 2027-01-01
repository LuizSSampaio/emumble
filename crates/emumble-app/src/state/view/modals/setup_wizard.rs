//! First-use setup wizard modal that guides the user through basic configuration.

use rune::tok::{self, type_};
use rune::{Color, El, ScrollSpec, col, el, row, text};

use crate::state::view::modals::settings::controls::{
    self, Filter, primary_button, secondary_button, space,
};
use crate::state::{AppState, SetupWizardStep, UiAction, theme};

mod devices;
mod processing;
mod summary;
mod voice;
mod welcome;

pub(super) fn render(s: &AppState) -> Option<El> {
    if !s.setup_wizard.open {
        return None;
    }
    let t = theme::current_theme();
    let content = match s.setup_wizard.step {
        SetupWizardStep::Welcome => welcome::render(),
        SetupWizardStep::Devices => devices::render(s),
        SetupWizardStep::Voice => voice::render(s),
        SetupWizardStep::Processing => processing::render(s),
        SetupWizardStep::Finish => summary::render(s),
    };
    let dialog = col()
        .key("setup-wizard-dialog")
        .role("dialog")
        .label("Setup Wizard")
        .w(820.0)
        .max_w_frac(0.94)
        .h(620.0)
        .max_h_frac(0.92)
        .radius(tok::radius::LG)
        .clip_rounded(tok::radius::LG)
        .fill(t.card)
        .border(1.0, t.card_border)
        .shadow(14.0, 42.0, t.shadow)
        .shadow(2.0, 8.0, t.shadow_soft)
        .modal(true, |s: &mut AppState| {
            s.dispatch(UiAction::CloseSetupWizard);
        })
        .child(header(s))
        .child(divider("setup-wizard-header-divider"))
        .child(content)
        .child(divider("setup-wizard-footer-divider"))
        .child(footer(s));
    let scrim = if theme::current_dark() {
        Color::BLACK.alpha(0.62)
    } else {
        Color::BLACK.alpha(0.32)
    };
    Some(
        el().key("setup-wizard-backdrop")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .center()
            .fill(scrim)
            .child(dialog),
    )
}

fn header(s: &AppState) -> El {
    let t = theme::current_theme();
    let step = s.setup_wizard.step;
    let accent = theme::current_accent(4);
    let mut progress = row()
        .key("setup-wizard-progress")
        .w_full()
        .min_w(0.0)
        .gap(space(tok::space::S1))
        .items_center()
        .flex_wrap();
    for candidate in SetupWizardStep::ALL {
        let active = candidate == step;
        let done = candidate.index() < step.index();
        let color = if active {
            accent
        } else if done {
            t.text
        } else {
            t.text_secondary
        };
        progress = progress.child(
            row()
                .key(format!("setup-wizard-progress-{}", candidate.key()))
                .gap(4.0)
                .items_center()
                .px(space(tok::space::S2))
                .py(space(tok::space::S1))
                .radius(tok::radius::SM)
                .fill(if active {
                    accent.alpha(0.14)
                } else {
                    Color::TRANSPARENT
                })
                .child(el().size(6.0, 6.0).radius(3.0).fill(if active || done {
                    accent
                } else {
                    t.text_secondary
                }))
                .child(
                    text(format!("{}. {}", candidate.number(), candidate.label()))
                        .key(format!("setup-wizard-progress-{}-label", candidate.key()))
                        .font(type_::MONO_CAPTION.mono())
                        .color(color),
                ),
        );
    }
    col()
        .key("setup-wizard-header")
        .w_full()
        .min_w(0.0)
        .gap(space(tok::space::S2))
        .px(space(24.0))
        .py(space(16.0))
        .child(
            row()
                .w_full()
                .min_w(0.0)
                .items_center()
                .justify_between()
                .flex_wrap()
                .child(
                    text("Set Up emumble")
                        .key("setup-wizard-title")
                        .font(type_::TITLE)
                        .color(t.text),
                )
                .child(
                    text(format!(
                        "Step {} of {}",
                        step.number(),
                        SetupWizardStep::ALL.len()
                    ))
                    .key("setup-wizard-step-count")
                    .font(type_::LABEL)
                    .color(t.text_secondary),
                ),
        )
        .child(progress)
}

fn footer(s: &AppState) -> El {
    let t = theme::current_theme();
    let wizard = &s.setup_wizard;
    let status = if let Some(err) = &wizard.save_error {
        text(err.clone())
            .key("setup-wizard-save-error")
            .font(type_::LABEL)
            .color(theme::current_accent(2))
            .wrap_anywhere()
    } else {
        text("Changes apply when you finish. You can reopen this wizard from Settings.")
            .key("setup-wizard-footer-hint")
            .font(type_::LABEL)
            .color(t.text_secondary)
            .wrap_anywhere()
    };
    let mut nav = row()
        .key("setup-wizard-nav")
        .min_w(0.0)
        .gap(space(tok::space::S2))
        .items_center()
        .flex_wrap()
        .child(secondary_button(
            "setup-wizard-skip",
            "Skip for now",
            UiAction::SetupWizardSkip,
        ));
    if wizard.step.previous().is_some() {
        nav = nav.child(secondary_button(
            "setup-wizard-back",
            "Back",
            UiAction::SetupWizardBack,
        ));
    }
    if wizard.step == SetupWizardStep::Finish {
        nav = nav.child(primary_button(
            "setup-wizard-finish",
            "Finish Setup",
            UiAction::SetupWizardFinish,
        ));
    } else {
        nav = nav.child(primary_button(
            "setup-wizard-next",
            "Next",
            UiAction::SetupWizardNext,
        ));
    }
    row()
        .key("setup-wizard-footer")
        .w_full()
        .min_w(0.0)
        .gap(space(tok::space::S3))
        .items_center()
        .justify_between()
        .flex_wrap()
        .px(space(24.0))
        .py(space(16.0))
        .child(col().grow(1.0).min_w(0.0).child(status))
        .child(nav)
}

pub(super) fn body(key: &str) -> El {
    col()
        .key(format!("setup-wizard-{key}-body"))
        .w_full()
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .padding(space(20.0))
        .gap(space(tok::space::S3))
        .scroll(ScrollSpec::default())
}

pub(super) fn heading(key: &str, title: &str, description: &str) -> El {
    let t = theme::current_theme();
    col()
        .key(format!("setup-wizard-{key}-heading"))
        .w_full()
        .gap(4.0)
        .child(
            text(title.to_owned())
                .key(format!("setup-wizard-{key}-title"))
                .font(type_::SECTION)
                .color(t.text),
        )
        .child(
            text(description.to_owned())
                .key(format!("setup-wizard-{key}-description"))
                .font(type_::LABEL)
                .color(t.text_secondary)
                .wrap_anywhere(),
        )
}

pub(super) fn section(key: &str, title: &str, rows: Vec<El>) -> El {
    controls::section(key, title, rows.into_iter().map(Some)).unwrap_or_else(|| col().key(key))
}

pub(super) fn setting_row(key: &str, label: &str, description: &str, control: El) -> El {
    controls::setting_row(key, &Filter::new(""), label, description, &[], control)
        .expect("empty filter matches every wizard row")
}

fn divider(key: &str) -> El {
    el().key(key.to_owned())
        .w_full()
        .h(1.0)
        .fill(theme::current_theme().separator)
        .a11y_hidden()
}
