//! Pure UI state model and `rune` view rendering for the `emumble` application shell.

use emumble_core::{
    AppEvent, ConnectionPhase, NoticeLevel, ServerEndpointKey, TrustedServerCertSummary,
};
use rune::tok::{self, type_};
use rune::{Cx, El, ScrollSpec, col, row, text};

/// Maximum number of recent notifications retained in [`AppState::notifications`].
pub const MAX_NOTIFICATIONS: usize = 100;

/// Active TOFU certificate verification challenge awaiting a user decision.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingTofuChallenge {
    pub endpoint: ServerEndpointKey,
    pub cert: TrustedServerCertSummary,
    pub previous_sha256: Option<String>,
}

/// Pure UI-thread state rendered by [`render`] / [`view`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppState {
    pub connection_phase: ConnectionPhase,
    pub pending_tofu: Option<PendingTofuChallenge>,
    pub notifications: Vec<(NoticeLevel, String)>,
    pub backend_ready: bool,
}

impl AppState {
    /// Returns `true` only when the connection phase is [`ConnectionPhase::Connected`].
    pub fn is_connected(&self) -> bool {
        self.connection_phase == ConnectionPhase::Connected
    }

    /// Returns a concise human-readable label for the current [`ConnectionPhase`].
    pub fn status_label(&self) -> &'static str {
        match self.connection_phase {
            ConnectionPhase::Disconnected => "Disconnected",
            ConnectionPhase::Connecting => "Connecting",
            ConnectionPhase::TofuPromptRequired => "Certificate verification required",
            ConnectionPhase::Connected => "Connected",
            ConnectionPhase::Reconnecting => "Reconnecting",
            ConnectionPhase::Disconnecting => "Disconnecting",
        }
    }

    /// Appends a notification while enforcing [`MAX_NOTIFICATIONS`] with FIFO eviction.
    pub fn push_notification(&mut self, level: NoticeLevel, message: String) {
        let excess = (self.notifications.len() + 1).saturating_sub(MAX_NOTIFICATIONS);
        if excess > 0 {
            self.notifications.drain(0..excess);
        }
        self.notifications.push((level, message));
    }

    /// Applies a single [`AppEvent`] and returns `true` when the UI should redraw.
    ///
    /// Note: [`AppEvent::Notification`] always appends via bounded FIFO eviction and returns
    /// `true`, even if the buffer was already full of identical entries.
    pub fn apply_event(&mut self, event: AppEvent) -> bool {
        match event {
            AppEvent::BackendReady => {
                if self.backend_ready {
                    false
                } else {
                    self.backend_ready = true;
                    true
                }
            }
            AppEvent::ConnectionStateChanged(phase) => {
                let phase_changed = self.connection_phase != phase;
                self.connection_phase = phase;
                let cleared_tofu = if phase != ConnectionPhase::TofuPromptRequired {
                    self.pending_tofu.take().is_some()
                } else {
                    false
                };
                phase_changed || cleared_tofu
            }
            AppEvent::TofuChallenge {
                endpoint,
                cert,
                previous_sha256,
            } => {
                let challenge = PendingTofuChallenge {
                    endpoint,
                    cert,
                    previous_sha256,
                };
                if self.connection_phase == ConnectionPhase::TofuPromptRequired
                    && self.pending_tofu.as_ref() == Some(&challenge)
                {
                    false
                } else {
                    self.connection_phase = ConnectionPhase::TofuPromptRequired;
                    self.pending_tofu = Some(challenge);
                    true
                }
            }
            AppEvent::Notification { level, message } => {
                self.push_notification(level, message);
                true
            }
        }
    }
}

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
