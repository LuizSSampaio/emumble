//! Central navigation metadata for Settings pages.
//!
//! Adding a page only requires a [`SettingsTab`] variant, a metadata entry here (icon and
//! search keywords), and a renderer arm in the parent `settings.rs` dispatch.

use rune::Icon;

use super::super::super::super::{SettingsGroup, SettingsTab};
use super::super::super::icons;
use super::controls::Filter;

struct PageMeta {
    tab: SettingsTab,
    keywords: &'static [&'static str],
}

const PAGES: [PageMeta; 11] = [
    PageMeta {
        tab: SettingsTab::VoiceAudio,
        keywords: &[
            "audio",
            "voice",
            "microphone",
            "speaker",
            "headphones",
            "device",
            "transmission",
            "ptt",
            "push to talk",
            "vad",
            "dsp",
            "opus",
            "echo",
            "noise",
            "gain",
            "volume",
        ],
    },
    PageMeta {
        tab: SettingsTab::ScreenShare,
        keywords: &[
            "screen share",
            "screen",
            "video",
            "stream",
            "vdo",
            "ninja",
            "encoder",
            "bitrate",
            "preset",
            "quality",
            "stun",
            "turn",
            "relay",
            "network",
            "desktop audio",
        ],
    },
    PageMeta {
        tab: SettingsTab::Appearance,
        keywords: &[
            "appearance",
            "theme",
            "dark",
            "light",
            "system",
            "color",
            "colour",
            "scheme",
            "palette",
            "density",
            "compact",
            "layout",
            "accent",
            "custom",
        ],
    },
    PageMeta {
        tab: SettingsTab::Layout,
        keywords: &[
            "layout",
            "panel",
            "panels",
            "move",
            "dock",
            "position",
            "orientation",
            "horizontal",
            "vertical",
            "split",
            "tabs",
            "add",
            "remove",
            "reset",
            "customize",
        ],
    },
    PageMeta {
        tab: SettingsTab::Notifications,
        keywords: &[
            "notifications",
            "notification",
            "toast",
            "alerts",
            "bell",
            "center",
        ],
    },
    PageMeta {
        tab: SettingsTab::Sounds,
        keywords: &[
            "sounds",
            "sound",
            "sound effects",
            "effects",
            "audio cue",
            "cue",
            "chime",
            "earcon",
            "volume",
            "mute",
            "deafen",
            "connect",
            "disconnect",
            "user join",
            "user leave",
        ],
    },
    PageMeta {
        tab: SettingsTab::Keybinds,
        keywords: &[
            "keybinds",
            "keyboard",
            "shortcuts",
            "shortcut",
            "hotkey",
            "mute",
            "deafen",
            "keys",
        ],
    },
    PageMeta {
        tab: SettingsTab::General,
        keywords: &[
            "general",
            "window",
            "tray",
            "minimize",
            "close",
            "setup",
            "wizard",
            "onboarding",
            "first use",
            "guide",
        ],
    },
    PageMeta {
        tab: SettingsTab::Updates,
        keywords: &[
            "updates", "update", "version", "github", "release", "upgrade", "install",
        ],
    },
    PageMeta {
        tab: SettingsTab::Advanced,
        keywords: &[
            "advanced",
            "debug",
            "diagnostics",
            "panel",
            "certificates",
            "certificate",
            "tls",
            "mtls",
            "identity",
            "security",
            "developer",
        ],
    },
    PageMeta {
        tab: SettingsTab::About,
        keywords: &[
            "about",
            "information",
            "info",
            "version",
            "build",
            "license",
            "licence",
            "github",
            "repository",
            "source",
            "links",
            "data",
            "paths",
            "config",
            "logs",
            "platform",
            "credits",
        ],
    },
];

fn meta_for(tab: SettingsTab) -> &'static PageMeta {
    PAGES
        .iter()
        .find(|page| page.tab == tab)
        .expect("every SettingsTab has navigation metadata")
}

pub(super) fn icon_for(tab: SettingsTab) -> &'static Icon {
    match tab {
        SettingsTab::VoiceAudio => &icons::MIC,
        SettingsTab::ScreenShare => &icons::SCREEN_SHARE,
        SettingsTab::Appearance => &icons::PALETTE,
        SettingsTab::Layout => &icons::GRID,
        SettingsTab::Notifications => &icons::BELL,
        SettingsTab::Sounds => &icons::VOLUME,
        SettingsTab::Keybinds => &icons::KEYBOARD,
        SettingsTab::General => &icons::WINDOW,
        SettingsTab::Updates => &icons::REFRESH,
        SettingsTab::Advanced => &icons::SLIDERS,
        SettingsTab::About => &icons::INFO,
    }
}

pub(super) fn page_matches(tab: SettingsTab, filter: &Filter) -> bool {
    let meta = meta_for(tab);
    let mut parts = Vec::with_capacity(meta.keywords.len() + 2);
    parts.push(tab.label());
    parts.push(tab.description());
    parts.extend_from_slice(meta.keywords);
    filter.matches(&parts)
}

pub(super) fn tabs_in_group(group: SettingsGroup) -> impl Iterator<Item = SettingsTab> {
    SettingsTab::ALL
        .into_iter()
        .filter(move |tab| tab.group() == group)
}
