//! Pure `rune` view rendering for [`AppState`].

use emumble_core::{ConnectionPhase, NoticeLevel};
use rune::tok::{self, type_};
use rune::{Cx, El, ScrollSpec, col, row, text};

use super::AppState;
use super::audio_views::render_audio_panel;
use super::mumble_views::render_mumble_summary;
use super::vdo_views::render_vdo_summary;

fn notice_prefix(level: NoticeLevel) -> &'static str {
    match level {
        NoticeLevel::Info => "INFO",
        NoticeLevel::Warning => "WARN",
        NoticeLevel::Error => "ERROR",
    }
}

/// Renders [`AppState`] into a `rune` element tree without performing I/O or blocking.
pub fn render(s: &AppState) -> El {
    let t = tok::theme(true);

    let badge_label = if s.backend_ready {
        "Backend Ready"
    } else {
        "Backend Starting"
    };
    let badge_accent = if s.backend_ready {
        tok::accent(4, true)
    } else {
        t.text_secondary
    };
    let badge_border = if s.backend_ready {
        tok::accent(4, true)
    } else {
        t.card_border
    };

    let header = row()
        .key("header")
        .w_full()
        .items_center()
        .justify_between()
        .child(
            text("emumble")
                .key("app-title")
                .font(type_::TITLE)
                .color(t.text),
        )
        .child(
            row()
                .key("backend-badge")
                .px(tok::space::S2)
                .py(tok::space::S1)
                .radius(tok::radius::SM)
                .fill(t.control_track)
                .border(1.0, badge_border)
                .child(text(badge_label).font(type_::LABEL).color(badge_accent)),
        );

    let phase_color = match s.connection_phase {
        ConnectionPhase::Connected => tok::accent(4, true),
        ConnectionPhase::TofuPromptRequired => tok::accent(3, true),
        ConnectionPhase::Connecting
        | ConnectionPhase::Reconnecting
        | ConnectionPhase::Disconnecting => tok::accent(0, true),
        ConnectionPhase::Disconnected => t.text_secondary,
    };

    let status_card = col()
        .key("status-card")
        .w_full()
        .padding(tok::space::S3)
        .gap(tok::space::S1)
        .radius(tok::radius::MD)
        .fill(t.card)
        .border(1.0, t.card_border)
        .child(
            text("Connection")
                .font(type_::SECTION)
                .color(t.text_secondary),
        )
        .child(
            text(s.status_label())
                .key("connection-phase")
                .font(type_::BODY)
                .color(phase_color),
        );

    let mut root = col()
        .key("app-root")
        .w_full()
        .h_full()
        .padding(tok::space::S6)
        .gap(tok::space::S3)
        .fill(t.bg)
        .child(header)
        .child(status_card);

    if let Some(tofu) = &s.pending_tofu {
        let mut tofu_card = col()
            .key("tofu-card")
            .w_full()
            .padding(tok::space::S3)
            .gap(tok::space::S1)
            .radius(tok::radius::MD)
            .fill(t.card)
            .border(1.0, tok::accent(3, true))
            .child(
                text("Server Certificate Verification")
                    .font(type_::SECTION)
                    .color(tok::accent(3, true)),
            )
            .child(
                text(tofu.endpoint.to_string())
                    .key("tofu-endpoint")
                    .font(type_::BODY)
                    .color(t.text)
                    .wrap(),
            );

        if let Some(subject) = &tofu.cert.subject {
            tofu_card = tofu_card.child(
                text(format!("Subject: {subject}"))
                    .font(type_::LABEL)
                    .color(t.text_secondary)
                    .wrap(),
            );
        }
        if let Some(issuer) = &tofu.cert.issuer {
            tofu_card = tofu_card.child(
                text(format!("Issuer: {issuer}"))
                    .font(type_::LABEL)
                    .color(t.text_secondary)
                    .wrap(),
            );
        }
        if !s.pending_tofu_san.is_empty() {
            tofu_card = tofu_card.child(
                text(format!("SAN: {}", s.pending_tofu_san.join(", ")))
                    .key("tofu-san")
                    .font(type_::LABEL)
                    .color(t.text_secondary)
                    .wrap(),
            );
        }

        tofu_card = tofu_card.child(
            text(format!("SHA-256: {}", tofu.cert.sha256_hex))
                .key("tofu-sha256")
                .font(type_::MONO_CAPTION.mono())
                .color(t.text)
                .wrap(),
        );

        if let Some(previous) = &tofu.previous_sha256 {
            tofu_card = tofu_card.child(
                text(format!("WARNING — Previous SHA-256: {previous}"))
                    .key("tofu-mismatch")
                    .font(type_::MONO_CAPTION.mono())
                    .color(tok::accent(3, true))
                    .wrap(),
            );
        }

        root = root.child(tofu_card);
    }

    if let Some(summary_card) = render_mumble_summary(s) {
        root = root.child(summary_card);
    }

    if let Some(vdo_card) = render_vdo_summary(s) {
        root = root.child(vdo_card);
    }

    root = root.child(render_audio_panel(s));

    let mut notice_list = col()
        .key("notifications-list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(tok::space::S1)
        .scroll(ScrollSpec::stick_bottom());

    if s.notifications.is_empty() {
        notice_list = notice_list.child(
            text("No notifications")
                .key("notifications-empty")
                .font(type_::LABEL)
                .color(t.text_secondary),
        );
    } else {
        for (idx, (level, message)) in s.notifications.iter().enumerate() {
            let level_color = match level {
                NoticeLevel::Info => t.text_secondary,
                NoticeLevel::Warning => tok::accent(3, true),
                NoticeLevel::Error => tok::accent(2, true),
            };
            notice_list = notice_list.child(
                row()
                    .key(format!("notice-{idx}"))
                    .w_full()
                    .gap(tok::space::S2)
                    .items_start()
                    .child(
                        text(notice_prefix(*level))
                            .font(type_::MONO_CAPTION.mono())
                            .color(level_color),
                    )
                    .child(
                        text(message.clone())
                            .grow(1.0)
                            .min_w(0.0)
                            .font(type_::BODY)
                            .color(t.text)
                            .wrap(),
                    ),
            );
        }
    }

    let notifications_card = col()
        .key("notifications-card")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(tok::space::S3)
        .gap(tok::space::S2)
        .radius(tok::radius::MD)
        .fill(t.card)
        .border(1.0, t.card_border)
        .child(
            text("Notifications")
                .font(type_::SECTION)
                .color(t.text_secondary),
        )
        .child(notice_list);

    root.child(notifications_card)
}

/// Standard `rune` view callback delegating to [`render`].
pub fn view(s: &AppState, _cx: &mut Cx<AppState>) -> El {
    render(s)
}
