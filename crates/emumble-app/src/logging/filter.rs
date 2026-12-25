//! `RUST_LOG` filter normalization and structured `tracing` subscriber assembly.

use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::{self as ts_fmt, MakeWriter};
use tracing_subscriber::prelude::*;

use super::DEFAULT_LOG_FILTER;
use super::file_writer::NonBlockingFileMakeWriter;

fn default_env_filter() -> EnvFilter {
    EnvFilter::builder()
        .with_regex(false)
        .parse(DEFAULT_LOG_FILTER)
        .unwrap_or_else(|_| EnvFilter::new("info"))
}

/// Parses an optional `RUST_LOG`-style filter specification without reading process environment.
///
/// Trims the outer string and every comma-separated directive token to avoid a slice-offset bug
/// in `tracing-subscriber` 0.3.24's `Directive::parse` when directives have leading whitespace.
/// Falls back to [`DEFAULT_LOG_FILTER`] with a diagnostic warning when `spec` is malformed.
pub fn build_env_filter(spec: Option<&str>) -> (EnvFilter, Option<String>) {
    let Some(raw) = spec.map(str::trim).filter(|s| !s.is_empty()) else {
        return (default_env_filter(), None);
    };

    let normalized: Vec<&str> = raw
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    if normalized.is_empty() {
        return (default_env_filter(), None);
    }

    let joined = normalized.join(",");
    match EnvFilter::builder().with_regex(false).parse(&joined) {
        Ok(filter) => (filter, None),
        Err(err) => (
            default_env_filter(),
            Some(format!(
                "invalid RUST_LOG={raw:?} ({err}); falling back to {DEFAULT_LOG_FILTER:?}"
            )),
        ),
    }
}

pub(super) fn read_rust_log_env() -> (Option<String>, Option<String>) {
    match std::env::var_os(EnvFilter::DEFAULT_ENV) {
        None => (None, None),
        Some(os) => match os.into_string() {
            Ok(s) => (Some(s), None),
            Err(_) => (
                None,
                Some("RUST_LOG is not valid UTF-8; falling back to default filter".to_owned()),
            ),
        },
    }
}

/// Builds a structured `tracing` subscriber combining a primary writer and an optional ANSI-free
/// non-blocking file writer under a single shared [`EnvFilter`].
pub fn build_subscriber<W>(
    filter: EnvFilter,
    primary_writer: W,
    primary_ansi: bool,
    file_writer: Option<NonBlockingFileMakeWriter>,
) -> impl tracing::Subscriber + Send + Sync + 'static
where
    W: for<'a> MakeWriter<'a> + Send + Sync + 'static,
{
    let primary_layer = ts_fmt::layer()
        .with_writer(primary_writer)
        .with_ansi(primary_ansi)
        .with_ansi_sanitization(true)
        .with_target(true)
        .with_level(true)
        .with_timer(ts_fmt::time::SystemTime);

    let file_layer = file_writer.map(|writer| {
        ts_fmt::layer()
            .with_writer(writer)
            .with_ansi(false)
            .with_ansi_sanitization(true)
            .with_target(true)
            .with_level(true)
            .with_timer(ts_fmt::time::SystemTime)
    });

    tracing_subscriber::registry()
        .with(filter)
        .with(primary_layer)
        .with(file_layer)
}
