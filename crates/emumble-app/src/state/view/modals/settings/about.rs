//! About emumble: version, build metadata, project links, and local data locations.

use emumble_core::config::CURRENT_SCHEMA_VERSION;
use emumble_core::{APP_VERSION, AppPaths};
use rune::tok::{self, type_};
use rune::{El, col, el, text};

use super::super::super::super::AppState;
use super::super::super::super::theme;
use super::controls::{Filter, section, setting_row, space};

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
        data_rows(filter),
    ) {
        out.push(data);
    }
    out
}

fn app_rows(filter: &Filter) -> Vec<Option<El>> {
    vec![
        info_row(
            "settings-about-application",
            filter,
            "Application",
            "emumble — native Mumble and VDO.ninja desktop client for Linux and Windows",
            &["emumble", "application", "client", "mumble", "vdo", "ninja"],
        ),
        info_row(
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
        info_row(
            "settings-about-version",
            filter,
            "Version",
            APP_VERSION,
            &["version", "release", "app version", "emumble version"],
        ),
        info_row(
            "settings-about-build",
            filter,
            "Build",
            build,
            &["build", "profile", "debug", "release"],
        ),
        info_row(
            "settings-about-platform",
            filter,
            "Platform",
            &platform_label(),
            &["platform", "os", "operating system", "architecture", "arch"],
        ),
        info_row(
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
            link_button("settings-about-link-repository-button", "Open", PROJECT_URL),
        ),
        setting_row(
            "settings-about-link-releases",
            filter,
            "GitHub releases",
            "Download the latest releases and release notes for Linux and Windows.",
            &["github", "releases", "download", "install", "changelog"],
            link_button("settings-about-link-releases-button", "Open", RELEASES_URL),
        ),
        setting_row(
            "settings-about-link-issues",
            filter,
            "Report an issue",
            "Browse existing reports or file a new issue on GitHub.",
            &["issues", "bug", "report", "feedback", "github"],
            link_button("settings-about-link-issues-button", "Open", ISSUES_URL),
        ),
    ]
}

fn data_rows(filter: &Filter) -> Vec<Option<El>> {
    let mut rows = vec![info_row(
        "settings-about-schema",
        filter,
        "Config schema",
        &format!("Version {CURRENT_SCHEMA_VERSION}"),
        &["schema", "config", "configuration", "version", "migration"],
    )];
    match AppPaths::resolve() {
        Ok(paths) => {
            rows.push(info_row(
                "settings-about-config-file",
                filter,
                "Configuration file",
                &paths.config_file().display().to_string(),
                &[
                    "config",
                    "configuration",
                    "settings",
                    "file",
                    "path",
                    "toml",
                ],
            ));
            rows.push(info_row(
                "settings-about-config-dir",
                filter,
                "Config directory",
                &paths.config_dir.display().to_string(),
                &["config", "configuration", "directory", "folder", "path"],
            ));
            rows.push(info_row(
                "settings-about-data-dir",
                filter,
                "Data directory",
                &paths.data_dir.display().to_string(),
                &[
                    "data",
                    "directory",
                    "folder",
                    "path",
                    "trusted",
                    "overrides",
                ],
            ));
            rows.push(info_row(
                "settings-about-certs-dir",
                filter,
                "Certificates directory",
                &paths.certs_dir.display().to_string(),
                &["certificates", "certificate", "certs", "identity", "path"],
            ));
            rows.push(info_row(
                "settings-about-logs-dir",
                filter,
                "Logs directory",
                &paths.logs_dir.display().to_string(),
                &[
                    "logs",
                    "log",
                    "directory",
                    "folder",
                    "path",
                    "troubleshooting",
                ],
            ));
        }
        Err(_) => {
            rows.push(info_row(
                "settings-about-data-unavailable",
                filter,
                "Application data",
                "Locations could not be resolved in this environment.",
                &["data", "paths", "config", "logs", "unavailable"],
            ));
        }
    }
    rows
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

fn info_row(key: &str, filter: &Filter, label: &str, value: &str, keywords: &[&str]) -> Option<El> {
    let mut haystack = Vec::with_capacity(keywords.len() + 2);
    haystack.push(label);
    haystack.push(value);
    haystack.extend_from_slice(keywords);
    if !filter.matches(&haystack) {
        return None;
    }
    filter.record_match();
    let t = theme::current_theme();
    Some(
        col()
            .key(key.to_owned())
            .w_full()
            .gap(2.0)
            .px(space(tok::space::S1))
            .py(space(tok::space::S2))
            .child(
                text(label.to_owned())
                    .key(format!("{key}-label"))
                    .font(type_::LABEL)
                    .color(t.text),
            )
            .child(
                text(value.to_owned())
                    .key(format!("{key}-value"))
                    .font(type_::MONO_CAPTION.mono())
                    .color(t.text_secondary)
                    .wrap(),
            ),
    )
}

fn link_button(key: &str, label: &str, url: &'static str) -> El {
    let t = theme::current_theme();
    let accent = theme::current_accent(0);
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
        .child(text(label.to_owned()).font(type_::LABEL).color(accent))
}
