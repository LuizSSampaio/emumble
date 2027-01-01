//! About emumble: version, build metadata, project links, and local data locations.

use emumble_core::APP_VERSION;
use rune::tok::{self, type_};
use rune::{El, el, text};

use super::super::super::super::AppState;
use super::super::super::super::theme;
use super::super::super::context_menu;
use super::controls::{Filter, section, setting_row, space};

mod data;

const PROJECT_URL: &str = "https://github.com/LuizSSampaio/emumble";
const RELEASES_URL: &str = "https://github.com/LuizSSampaio/emumble/releases";
const ISSUES_URL: &str = "https://github.com/LuizSSampaio/emumble/issues";

pub(super) fn sections(_s: &AppState, filter: &Filter) -> Vec<El> {
    let mut out = Vec::new();
    if let Some(app) = section(
        "settings-about-app-section",
        "About emumble",
        app_rows(filter),
    ) {
        out.push(app);
    }
    if let Some(build) = section(
        "settings-about-build-section",
        "Version & Build",
        build_rows(filter),
    ) {
        out.push(build);
    }
    if let Some(links) = section(
        "settings-about-links-section",
        "Project Links",
        link_rows(filter),
    ) {
        out.push(links);
    }
    if let Some(data) = section(
        "settings-about-data-section",
        "Application Data",
        data::data_rows(filter),
    ) {
        out.push(data);
    }
    out
}

fn app_rows(filter: &Filter) -> Vec<Option<El>> {
    vec![
        data::info_row(
            "settings-about-application",
            filter,
            "Application",
            "emumble — native Mumble and VDO.ninja desktop client for Linux and Windows",
            &["emumble", "application", "client", "mumble", "vdo", "ninja"],
        ),
        data::info_row(
            "settings-about-license",
            filter,
            "License",
            env!("CARGO_PKG_LICENSE"),
            &["license", "licence", "mit", "apache", "open source"],
        ),
    ]
}

fn build_rows(filter: &Filter) -> Vec<Option<El>> {
    let build = if cfg!(debug_assertions) {
        "Debug build"
    } else {
        "Release build"
    };
    vec![
        data::info_row(
            "settings-about-version",
            filter,
            "Version",
            APP_VERSION,
            &["version", "release", "app version", "emumble version"],
        ),
        data::info_row(
            "settings-about-build",
            filter,
            "Build",
            build,
            &["build", "profile", "debug", "release"],
        ),
        data::info_row(
            "settings-about-platform",
            filter,
            "Platform",
            &platform_label(),
            &["platform", "os", "operating system", "architecture", "arch"],
        ),
        data::info_row(
            "settings-about-ui",
            filter,
            "Interface",
            "Rust + rune UI",
            &["rust", "rune", "ui", "framework", "toolkit"],
        ),
    ]
}

fn link_rows(filter: &Filter) -> Vec<Option<El>> {
    vec![
        setting_row(
            "settings-about-link-repository",
            filter,
            "GitHub repository",
            PROJECT_URL,
            &["github", "repository", "source", "code", "project"],
            link_button(
                "settings-about-link-repository-button",
                "Open",
                "GitHub repository",
                PROJECT_URL,
            ),
        ),
        setting_row(
            "settings-about-link-releases",
            filter,
            "GitHub releases",
            "Download the latest releases and release notes for Linux and Windows.",
            &["github", "releases", "download", "install", "changelog"],
            link_button(
                "settings-about-link-releases-button",
                "Open",
                "GitHub releases",
                RELEASES_URL,
            ),
        ),
        setting_row(
            "settings-about-link-issues",
            filter,
            "Report an issue",
            "Browse existing reports or file a new issue on GitHub.",
            &["issues", "bug", "report", "feedback", "github"],
            link_button(
                "settings-about-link-issues-button",
                "Open",
                "Report an issue",
                ISSUES_URL,
            ),
        ),
    ]
}

fn platform_label() -> String {
    let os = match std::env::consts::OS {
        "linux" => "Linux",
        "windows" => "Windows",
        "macos" => "macOS",
        other => other,
    };
    format!("{os} {}", std::env::consts::ARCH)
}

fn link_button(key: &str, label: &str, title: &str, url: &'static str) -> El {
    let t = theme::current_theme();
    let accent = theme::current_accent(0);
    context_menu::attach(
        el().key(key.to_owned())
            .role("link")
            .label(label.to_owned())
            .focusable(true)
            .px(space(tok::space::S3))
            .py(space(tok::space::S2))
            .radius(tok::radius::SM)
            .fill(t.control_track)
            .border(1.0, t.card_border)
            .hover(t.hover)
            .press(t.press)
            .on_press(move |_s: &mut AppState, tx: &mut rune::Tx| {
                let _ = tx.open_url(url);
            })
            .child(text(label.to_owned()).font(type_::LABEL).color(accent)),
        crate::state::ContextTarget::ExternalLink {
            label: title.to_owned(),
            url: url.to_owned(),
        },
    )
}
