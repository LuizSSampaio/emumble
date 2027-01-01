//! Application data directory rows and reusable copyable info row for Settings -> About.

use emumble_core::AppPaths;
use emumble_core::config::CURRENT_SCHEMA_VERSION;
use rune::tok::{self, type_};
use rune::{El, col, text};

use super::super::super::super::super::theme;
use super::super::super::super::context_menu;
use super::super::controls::{Filter, space};

pub(super) fn data_rows(filter: &Filter) -> Vec<Option<El>> {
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

pub(super) fn info_row(
    key: &str,
    filter: &Filter,
    label: &str,
    value: &str,
    keywords: &[&str],
) -> Option<El> {
    let mut haystack = Vec::with_capacity(keywords.len() + 2);
    haystack.push(label);
    haystack.push(value);
    haystack.extend_from_slice(keywords);
    if !filter.matches(&haystack) {
        return None;
    }
    filter.record_match();
    let t = theme::current_theme();
    let value_el = context_menu::attach_copyable_selection_menu(
        text(value.to_owned())
            .key(format!("{key}-value"))
            .font(type_::MONO_CAPTION.mono())
            .color(t.text_secondary)
            .wrap_anywhere()
            .selectable(true),
        format!("Copy {label}"),
        value.to_owned(),
    );
    Some(context_menu::attach(
        col()
            .key(key.to_owned())
            .w_full()
            .gap(2.0)
            .px(space(tok::space::S1))
            .py(space(tok::space::S2))
            .selection_group(true)
            .child(
                text(label.to_owned())
                    .key(format!("{key}-label"))
                    .font(type_::LABEL)
                    .color(t.text),
            )
            .child(value_el),
        crate::state::ContextTarget::CopyableValue {
            label: label.to_owned(),
            value: value.to_owned(),
        },
    ))
}
