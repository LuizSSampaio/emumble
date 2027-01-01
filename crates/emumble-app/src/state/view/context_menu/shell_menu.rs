//! Context menus for top/status bars, links, copyable values, layout tabs, and summary cards.

use emumble_core::VoiceTransportKind;

use super::super::super::{
    AppState, LayoutAction, SettingsTab, SummaryCardKind, UiAction, panel_label, theme,
};
use super::super::icons;
use super::{ContextMenuEntry, FloatingContextMenu};

mod notifications;

pub(in crate::state::view) use notifications::attach_copyable_selection_menu;
pub(super) use notifications::{populate_notification, populate_toast};

pub(super) fn populate_server_status(s: &AppState, menu: &mut FloatingContextMenu) {
    let blue = theme::current_accent(0);
    let red = theme::current_accent(2);
    let channel = s
        .current_channel_id()
        .and_then(|id| s.channels.get(&id))
        .map(|ch| ch.name.as_str())
        .unwrap_or("No channel");
    let status = format!("{} · {channel}", s.server_connection_label());
    menu.push(ContextMenuEntry::header(
        "context-server-status-title",
        "Server Status",
    ));
    if let Some(endpoint) = s.connected_endpoint() {
        menu.push(ContextMenuEntry::copy_text(
            "context-server-copy-address",
            "Copy Server Address",
            endpoint.to_string(),
        ));
    }
    menu.push(ContextMenuEntry::copy_text(
        "context-server-copy-status",
        "Copy Status",
        status,
    ));
    menu.push(ContextMenuEntry::action(
        "context-server-bookmarks",
        "Open Bookmarks",
        &icons::CONNECT,
        blue,
        UiAction::OpenBookmarks,
    ));
    if s.is_connected() {
        menu.push(ContextMenuEntry::action(
            "context-server-disconnect",
            "Disconnect",
            &icons::DISCONNECT,
            red,
            UiAction::Disconnect,
        ));
    }
    menu.push(ContextMenuEntry::action(
        "context-server-settings",
        "Settings",
        &icons::COG,
        theme::current_theme().text_secondary,
        UiAction::OpenSettings,
    ));
}

pub(super) fn populate_status_bar(s: &AppState, menu: &mut FloatingContextMenu) {
    let blue = theme::current_accent(0);
    let green = theme::current_accent(4);
    let red = theme::current_accent(2);
    let transport = match s.voice_transport {
        Some(VoiceTransportKind::Udp) => "UDP",
        Some(VoiceTransportKind::TcpTunnel) => "TCP Tunnel",
        None => "No Voice Transport",
    };
    let rtt = s
        .voice_metrics
        .as_ref()
        .and_then(|m| m.rtt_ms)
        .map_or_else(|| "RTT n/a".to_owned(), |ms| format!("RTT {ms} ms"));
    let summary = format!(
        "Mic {:.1} dBFS | {transport} | {rtt}",
        s.audio_meter.input_dbfs()
    );
    menu.push(ContextMenuEntry::header(
        "context-status-bar-title",
        "Voice Status",
    ));
    menu.push(ContextMenuEntry::action(
        "context-status-mute",
        if s.self_muted { "Unmute" } else { "Self Mute" },
        if s.self_muted {
            &icons::MIC
        } else {
            &icons::MIC_OFF
        },
        if s.self_muted { green } else { red },
        UiAction::ToggleSelfMute,
    ));
    menu.push(ContextMenuEntry::action(
        "context-status-deafen",
        if s.self_deafened {
            "Undeafen"
        } else {
            "Self Deafen"
        },
        if s.self_deafened {
            &icons::HEADPHONES
        } else {
            &icons::HEADPHONES_OFF
        },
        if s.self_deafened { green } else { red },
        UiAction::ToggleSelfDeaf,
    ));
    menu.push(ContextMenuEntry::copy_text(
        "context-status-copy",
        "Copy Voice Status",
        summary,
    ));
    menu.push(ContextMenuEntry::action(
        "context-status-audio-settings",
        "Audio Settings",
        &icons::COG,
        blue,
        UiAction::OpenSettingsTab(SettingsTab::VoiceAudio),
    ));
    menu.push(ContextMenuEntry::action(
        "context-status-notifications",
        "Notifications",
        &icons::BELL,
        theme::current_accent(3),
        UiAction::ToggleNotificationCenter,
    ));
}

pub(super) fn populate_external_link(label: &str, url: &str, menu: &mut FloatingContextMenu) {
    menu.push(ContextMenuEntry::header(
        "context-link-title",
        label.to_owned(),
    ));
    menu.push(ContextMenuEntry::open_url(
        "context-link-open",
        "Open Link",
        url.to_owned(),
    ));
    menu.push(ContextMenuEntry::copy_text(
        "context-link-copy",
        "Copy Link Address",
        url.to_owned(),
    ));
}

pub(super) fn populate_copyable_value(label: &str, value: &str, menu: &mut FloatingContextMenu) {
    menu.push(ContextMenuEntry::header(
        "context-value-title",
        label.to_owned(),
    ));
    menu.push(ContextMenuEntry::copy_text(
        "context-value-copy",
        format!("Copy {label}"),
        value.to_owned(),
    ));
}

pub(super) fn populate_layout_tab(
    _s: &AppState,
    split_id: &str,
    index: usize,
    panel_id: &str,
    menu: &mut FloatingContextMenu,
) {
    let blue = theme::current_accent(0);
    menu.push(ContextMenuEntry::header(
        "context-layout-tab-title",
        panel_label(panel_id).to_owned(),
    ));
    menu.push(ContextMenuEntry::action(
        "context-layout-tab-select",
        "Select Tab",
        &icons::WINDOW,
        blue,
        UiAction::Layout(LayoutAction::SelectSplitTab {
            split_id: split_id.to_owned(),
            index,
        }),
    ));
    menu.push(ContextMenuEntry::action(
        "context-layout-tab-reset",
        "Reset Panel Size",
        &icons::REFRESH,
        blue,
        UiAction::ResetPanelSize(panel_id.to_owned()),
    ));
}

pub(super) fn populate_summary_card(
    s: &AppState,
    kind: SummaryCardKind,
    menu: &mut FloatingContextMenu,
) {
    let (title, summary) = match kind {
        SummaryCardKind::Audio => (
            "Audio Summary",
            format!(
                "Mic {:.1} dBFS | Devices: {} in / {} out",
                s.audio_meter.input_dbfs(),
                s.audio_inputs.len(),
                s.audio_outputs.len()
            ),
        ),
        SummaryCardKind::Mumble => (
            "Mumble Summary",
            format!(
                "Status: {} | Channels: {} | Users: {}",
                s.status_label(),
                s.channels.len(),
                s.users.len()
            ),
        ),
        SummaryCardKind::Vdo => (
            "Screen Share Summary",
            format!(
                "VDO Signaling: {:?} | Streams: {}",
                s.vdo_signaling_state,
                s.vdo_streams.len()
            ),
        ),
    };
    menu.push(ContextMenuEntry::header("context-summary-title", title));
    menu.push(ContextMenuEntry::copy_text(
        "context-summary-copy",
        "Copy Summary",
        summary,
    ));
}
