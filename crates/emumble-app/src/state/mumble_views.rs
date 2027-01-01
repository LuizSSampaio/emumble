//! Read-only Phase 2 Mumble session, voice, and chat summary card for `rune`.

use super::theme;
use emumble_core::{RichTextBlock, VoiceTransportKind};
use rune::tok::{self, type_};
use rune::{El, col, text};

use super::AppState;

fn voice_transport_label(kind: Option<VoiceTransportKind>) -> &'static str {
    match kind {
        Some(VoiceTransportKind::Udp) => "UDP (OCB2-AES128)",
        Some(VoiceTransportKind::TcpTunnel) => "TCP Tunnel",
        None => "Inactive",
    }
}

fn blocks_plain_snippet(blocks: &[RichTextBlock], max_chars: usize) -> String {
    let mut out = String::new();
    for block in blocks {
        for span in &block.spans {
            if out.chars().count() >= max_chars {
                break;
            }
            if !out.is_empty() && !out.ends_with(' ') && !span.text.starts_with(' ') {
                out.push(' ');
            }
            for ch in span.text.chars() {
                if out.chars().count() >= max_chars {
                    out.push_str("...");
                    return out;
                }
                out.push(ch);
            }
        }
    }
    out
}

/// Renders a slim read-only Mumble session summary card showing connection status,
/// channel/user counts, active voice transport, and latest chat snippet.
pub(super) fn render_mumble_summary(s: &AppState) -> Option<El> {
    let has_session_data = s.is_connected()
        || s.server_snapshot.is_some()
        || !s.channels.is_empty()
        || !s.users.is_empty()
        || !s.chat_messages.is_empty()
        || s.voice_transport.is_some()
        || !s.ping_results.is_empty()
        || !s.client_identities.is_empty();

    if !has_session_data {
        return None;
    }

    let t = theme::current_theme();
    let mut card = col()
        .key("mumble-summary-card")
        .w_full()
        .min_w(0.0)
        .padding(theme::current_space(tok::space::S3))
        .gap(theme::current_space(tok::space::S1))
        .radius(tok::radius::MD)
        .clip_rounded(tok::radius::MD)
        .fill(t.card)
        .border(1.0, t.card_border)
        .child(
            text("Mumble Session Summary")
                .font(type_::SECTION)
                .color(t.text_secondary),
        )
        .child(
            text(format!(
                "Status: {} | Channels: {} | Users: {}",
                s.status_label(),
                s.channels.len(),
                s.users.len()
            ))
            .key("mumble-session-counts")
            .font(type_::LABEL)
            .color(t.text)
            .wrap_anywhere(),
        );

    let transport_line = match &s.voice_metrics {
        Some(metrics) => format!(
            "Voice: {} | Speaking: {} | RTT: {}",
            voice_transport_label(Some(metrics.transport)),
            s.speaking_sessions.len(),
            metrics
                .rtt_ms
                .map_or_else(|| "n/a".to_owned(), |ms| format!("{ms} ms"))
        ),
        None => format!(
            "Voice: {} | Speaking: {}",
            voice_transport_label(s.voice_transport),
            s.speaking_sessions.len()
        ),
    };
    card = card.child(
        text(transport_line)
            .key("mumble-voice-summary")
            .font(type_::LABEL)
            .color(t.text_secondary)
            .wrap_anywhere(),
    );

    if let Some(latest_chat) = s.chat_messages.back() {
        let sender = latest_chat
            .actor_session
            .and_then(|sess| s.users.get(&sess).map(|u| u.name.as_str()))
            .unwrap_or("Server");
        let snippet = blocks_plain_snippet(&latest_chat.spans, 96);
        let display = if snippet.is_empty() {
            format!("Latest chat ({sender}): [formatted message]")
        } else {
            format!("Latest chat ({sender}): {snippet}")
        };
        card = card.child(
            text(display)
                .key("mumble-latest-chat")
                .font(type_::LABEL)
                .color(t.text)
                .wrap_anywhere(),
        );
    }

    if !s.ping_results.is_empty() {
        card = card.child(
            text(format!("Probed servers: {}", s.ping_results.len()))
                .key("mumble-ping-count")
                .font(type_::LABEL)
                .color(t.text_secondary),
        );
    }

    if !s.client_identities.is_empty() {
        card = card.child(
            text(format!("Client identities: {}", s.client_identities.len()))
                .key("mumble-identity-count")
                .font(type_::LABEL)
                .color(t.text_secondary),
        );
    }

    Some(super::view::attach_context_menu(
        card,
        super::ContextTarget::SummaryCard(super::SummaryCardKind::Mumble),
    ))
}
