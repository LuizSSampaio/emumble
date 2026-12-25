//! Structured `tracing` initialization, non-blocking file logging, and secret redaction helpers.

use std::fmt;
use std::fs::{DirBuilder, File, OpenOptions};
use std::io::{self, BufWriter, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::thread::{self, JoinHandle};

use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::{self as ts_fmt, MakeWriter};
use tracing_subscriber::prelude::*;

/// Default log filter when `RUST_LOG` is unset, empty, or malformed.
pub const DEFAULT_LOG_FILTER: &str = "info,emumble=debug,emumble_app=debug";

/// Log file name created inside the configured `logs_dir`.
pub const LOG_FILE_NAME: &str = "emumble.log";

/// Canonical placeholder substituted for redacted secrets (matches `emumble-core`).
pub const REDACTED: &str = "[REDACTED]";

/// Placeholder substituted for redacted PEM blocks.
const REDACTED_PEM: &str = "[REDACTED PEM BLOCK]";

/// Bounded capacity of the background file-log channel.
const LOG_CHANNEL_CAPACITY: usize = 4096;

/// Sensitive URL query/fragment parameter names compared case-insensitively.
const SENSITIVE_URL_KEYS: &[&str] = &[
    "password",
    "pass",
    "pwd",
    "token",
    "access_token",
    "refresh_token",
    "auth",
    "secret",
    "key",
    "apikey",
    "api_key",
    "room_password",
    "sig",
    "signature",
    "credential",
    "credentials",
];

static INIT_MUTEX: Mutex<()> = Mutex::new(());
static INIT_ONCE: OnceLock<()> = OnceLock::new();

/// Outcome returned by [`init_logging`] and [`try_init`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoggingStatus {
    /// This call installed the global `tracing` subscriber.
    Initialized,
    /// A global `tracing` subscriber was already installed; the existing one was preserved.
    AlreadyInitialized,
}

enum FileLogMsg {
    Line(Vec<u8>),
    Flush(mpsc::SyncSender<()>),
    Shutdown,
}

/// Non-blocking [`MakeWriter`] backed by a bounded channel feeding `"emumble-log-writer"`.
#[derive(Clone)]
pub struct NonBlockingFileMakeWriter {
    tx: mpsc::SyncSender<FileLogMsg>,
    dropped: Arc<AtomicUsize>,
}

/// Per-event writer handle produced by [`NonBlockingFileMakeWriter`].
pub struct NonBlockingFileWriter<'a> {
    tx: &'a mpsc::SyncSender<FileLogMsg>,
    dropped: &'a AtomicUsize,
}

impl<'a> MakeWriter<'a> for NonBlockingFileMakeWriter {
    type Writer = NonBlockingFileWriter<'a>;

    fn make_writer(&'a self) -> Self::Writer {
        NonBlockingFileWriter {
            tx: &self.tx,
            dropped: &self.dropped,
        }
    }
}

impl Write for NonBlockingFileWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.tx.try_send(FileLogMsg::Line(buf.to_vec())).is_err() {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Owns the background file-log writer thread and flushes/joins cleanly on drop.
#[must_use = "dropping FileWriterHandle flushes and stops the background log writer thread"]
pub struct FileWriterHandle {
    tx: mpsc::SyncSender<FileLogMsg>,
    join: Option<JoinHandle<()>>,
    dropped: Arc<AtomicUsize>,
    path: PathBuf,
}

impl FileWriterHandle {
    /// Creates a cloneable non-blocking [`MakeWriter`] attached to this background writer.
    pub fn make_writer(&self) -> NonBlockingFileMakeWriter {
        NonBlockingFileMakeWriter {
            tx: self.tx.clone(),
            dropped: Arc::clone(&self.dropped),
        }
    }

    /// Returns the opened log file path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Returns the number of log writes dropped due to backpressure, disconnect, or write errors.
    pub fn dropped_events(&self) -> usize {
        self.dropped.load(Ordering::Relaxed)
    }

    /// Requests a synchronous flush of all previously queued log writes.
    pub fn flush(&self) -> io::Result<()> {
        let (ack_tx, ack_rx) = mpsc::sync_channel(1);
        self.tx
            .send(FileLogMsg::Flush(ack_tx))
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "log writer thread stopped"))?;
        ack_rx
            .recv()
            .map_err(|_| io::Error::new(io::ErrorKind::BrokenPipe, "log writer thread stopped"))
    }

    fn shutdown(&mut self) {
        if let Some(join) = self.join.take() {
            let _ = self.tx.send(FileLogMsg::Shutdown);
            let _ = join.join();
        }
    }
}

impl Drop for FileWriterHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Guard returned by [`init_logging`]; keep alive for the lifetime of `main`.
#[must_use = "dropping LogGuard flushes and stops the background file log writer"]
pub struct LogGuard {
    status: LoggingStatus,
    file_path: Option<PathBuf>,
    warnings: Vec<String>,
    worker: Option<FileWriterHandle>,
}

impl LogGuard {
    /// Reports whether this call installed the global subscriber or reused an existing one.
    pub fn status(&self) -> LoggingStatus {
        self.status
    }

    /// Returns the active log file path, if file logging was successfully initialized.
    pub fn file_path(&self) -> Option<&Path> {
        self.file_path.as_deref()
    }

    /// Returns non-fatal warnings encountered during filter parsing or log file setup.
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// Returns the number of file-log writes dropped due to backpressure or write failure.
    pub fn dropped_events(&self) -> usize {
        self.worker
            .as_ref()
            .map_or(0, FileWriterHandle::dropped_events)
    }

    /// Flushes all buffered file-log events; no-op when file logging is not active.
    pub fn flush(&self) -> io::Result<()> {
        match &self.worker {
            Some(worker) => worker.flush(),
            None => Ok(()),
        }
    }
}

impl Drop for LogGuard {
    fn drop(&mut self) {
        if let Some(mut worker) = self.worker.take() {
            worker.shutdown();
        }
    }
}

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

fn read_rust_log_env() -> (Option<String>, Option<String>) {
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

/// Opens `logs_dir/emumble.log` in append mode, creating missing directories with Unix mode `0o700`
/// and opening/tightening the regular log file to Unix mode `0o600`.
pub fn open_log_file(logs_dir: &Path) -> io::Result<(File, PathBuf)> {
    if !logs_dir.exists() {
        let mut builder = DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(logs_dir)?;
    } else if !logs_dir.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::NotADirectory,
            format!(
                "log directory path is not a directory: {}",
                logs_dir.display()
            ),
        ));
    }

    let path = logs_dir.join(LOG_FILE_NAME);
    let mut opts = OpenOptions::new();
    opts.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let file = opts.open(&path)?;

    if !file.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("log file path is not a regular file: {}", path.display()),
        ));
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = file.set_permissions(std::fs::Permissions::from_mode(0o600));
    }

    Ok((file, path))
}

/// Starts the dedicated `"emumble-log-writer"` thread for `logs_dir/emumble.log`.
pub fn start_file_writer(logs_dir: &Path) -> Result<FileWriterHandle, String> {
    let (file, path) = open_log_file(logs_dir).map_err(|err| {
        format!(
            "failed to open log file under {}: {err}; continuing with stderr logging",
            logs_dir.display()
        )
    })?;

    let (tx, rx) = mpsc::sync_channel::<FileLogMsg>(LOG_CHANNEL_CAPACITY);
    let dropped = Arc::new(AtomicUsize::new(0));
    let worker_dropped = Arc::clone(&dropped);

    let join = thread::Builder::new()
        .name("emumble-log-writer".to_owned())
        .spawn(move || run_file_writer(file, rx, worker_dropped))
        .map_err(|err| {
            format!("failed to spawn log writer thread: {err}; continuing with stderr logging")
        })?;

    Ok(FileWriterHandle {
        tx,
        join: Some(join),
        dropped,
        path,
    })
}

fn run_file_writer(file: File, rx: mpsc::Receiver<FileLogMsg>, dropped: Arc<AtomicUsize>) {
    let mut writer = BufWriter::new(file);
    let mut pending_acks: Vec<mpsc::SyncSender<()>> = Vec::new();

    while let Ok(msg) = rx.recv() {
        let mut should_stop = false;
        match msg {
            FileLogMsg::Line(bytes) => {
                if writer.write_all(&bytes).is_err() {
                    dropped.fetch_add(1, Ordering::Relaxed);
                }
                loop {
                    match rx.try_recv() {
                        Ok(FileLogMsg::Line(next)) => {
                            if writer.write_all(&next).is_err() {
                                dropped.fetch_add(1, Ordering::Relaxed);
                            }
                        }
                        Ok(FileLogMsg::Flush(ack)) => {
                            pending_acks.push(ack);
                        }
                        Ok(FileLogMsg::Shutdown) => {
                            should_stop = true;
                            break;
                        }
                        Err(mpsc::TryRecvError::Empty) => break,
                        Err(mpsc::TryRecvError::Disconnected) => {
                            should_stop = true;
                            break;
                        }
                    }
                }
            }
            FileLogMsg::Flush(ack) => {
                pending_acks.push(ack);
            }
            FileLogMsg::Shutdown => {
                should_stop = true;
            }
        }

        let _ = writer.flush();
        for ack in pending_acks.drain(..) {
            let _ = ack.send(());
        }
        if should_stop {
            break;
        }
    }

    let _ = writer.flush();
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

/// Initializes the global `tracing` subscriber idempotently and thread-safely.
///
/// Subsequent calls return [`LoggingStatus::AlreadyInitialized`] immediately without creating
/// directories, opening files, or spawning background threads.
pub fn init_logging(logs_dir: Option<&Path>) -> LogGuard {
    let _init_lock = INIT_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
    if INIT_ONCE.get().is_some() {
        return LogGuard {
            status: LoggingStatus::AlreadyInitialized,
            file_path: None,
            warnings: Vec::new(),
            worker: None,
        };
    }

    let mut warnings = Vec::new();
    let (env_spec, env_warning) = read_rust_log_env();
    if let Some(warning) = env_warning {
        warnings.push(warning);
    }

    let (filter, filter_warning) = build_env_filter(env_spec.as_deref());
    if let Some(warning) = filter_warning {
        warnings.push(warning);
    }

    let mut file_path = None;
    let mut file_make_writer = None;
    let mut worker = None;
    if let Some(dir) = logs_dir {
        match start_file_writer(dir) {
            Ok(handle) => {
                file_path = Some(handle.path().to_path_buf());
                file_make_writer = Some(handle.make_writer());
                worker = Some(handle);
            }
            Err(warning) => warnings.push(warning),
        }
    }

    let stderr_ansi =
        io::stderr().is_terminal() && std::env::var_os("NO_COLOR").is_none_or(|v| v.is_empty());
    let subscriber = build_subscriber(filter, io::stderr, stderr_ansi, file_make_writer);

    match subscriber.try_init() {
        Ok(()) => {
            let _ = INIT_ONCE.set(());
            for warning in &warnings {
                tracing::warn!("{warning}");
            }
            LogGuard {
                status: LoggingStatus::Initialized,
                file_path,
                warnings,
                worker,
            }
        }
        Err(_) => {
            let _ = INIT_ONCE.set(());
            if let Some(mut handle) = worker.take() {
                handle.shutdown();
            }
            LogGuard {
                status: LoggingStatus::AlreadyInitialized,
                file_path: None,
                warnings,
                worker: None,
            }
        }
    }
}

/// Convenience wrapper initializing stderr-only logging and returning its [`LoggingStatus`].
pub fn try_init() -> LoggingStatus {
    let guard = init_logging(None);
    guard.status()
}

/// Redacts any secret string to [`REDACTED`].
pub fn redact_secret(_value: &str) -> &'static str {
    REDACTED
}

/// Redacts an optional secret string while preserving presence (`Some` vs `None`).
pub fn redact_opt(value: Option<&str>) -> Option<&'static str> {
    value.map(|_| REDACTED)
}

/// Wrapper type whose [`fmt::Debug`] and [`fmt::Display`] always emit [`REDACTED`].
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Redacted<T>(T);

impl<T> Redacted<T> {
    pub fn new(value: T) -> Self {
        Self(value)
    }

    pub fn expose(&self) -> &T {
        &self.0
    }

    pub fn into_inner(self) -> T {
        self.0
    }
}

impl<T> fmt::Debug for Redacted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED)
    }
}

impl<T> fmt::Display for Redacted<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(REDACTED)
    }
}

fn is_sensitive_url_key(key: &str) -> bool {
    SENSITIVE_URL_KEYS
        .iter()
        .any(|candidate| key.eq_ignore_ascii_case(candidate))
}

fn redact_kv_segment(segment: &str, out: &mut String) {
    let mut start = 0;
    for (idx, ch) in segment.char_indices() {
        if ch == '&' || ch == ';' {
            redact_single_param(&segment[start..idx], out);
            out.push(ch);
            start = idx + ch.len_utf8();
        }
    }
    redact_single_param(&segment[start..], out);
}

fn redact_single_param(param: &str, out: &mut String) {
    if let Some((key, _value)) = param.split_once('=')
        && is_sensitive_url_key(key)
    {
        out.push_str(key);
        out.push('=');
        out.push_str(REDACTED);
        return;
    }
    out.push_str(param);
}

/// Redacts URL userinfo (`user[:pass]@`, including IPv6 hosts) and sensitive query/fragment keys.
pub fn redact_url(url: &str) -> String {
    let scheme_end = url.find("://").map_or(0, |pos| pos + 3);
    let after_scheme = &url[scheme_end..];
    let authority_len = after_scheme
        .find(['/', '?', '#'])
        .unwrap_or(after_scheme.len());
    let authority = &after_scheme[..authority_len];
    let tail = &after_scheme[authority_len..];

    let mut out = String::with_capacity(url.len());
    out.push_str(&url[..scheme_end]);

    if let Some(at_pos) = authority.rfind('@') {
        out.push_str(REDACTED);
        out.push('@');
        out.push_str(&authority[at_pos + 1..]);
    } else {
        out.push_str(authority);
    }

    let (before_frag, fragment) = match tail.split_once('#') {
        Some((before, frag)) => (before, Some(frag)),
        None => (tail, None),
    };

    if let Some((path, query)) = before_frag.split_once('?') {
        out.push_str(path);
        out.push('?');
        redact_kv_segment(query, &mut out);
    } else {
        out.push_str(before_frag);
    }

    if let Some(frag) = fragment {
        out.push('#');
        if let Some((frag_path, frag_query)) = frag.split_once('?') {
            out.push_str(frag_path);
            out.push('?');
            redact_kv_segment(frag_query, &mut out);
        } else {
            redact_kv_segment(frag, &mut out);
        }
    }

    out
}

/// Redacts closed `-----BEGIN ...-----`..`-----END ...-----` PEM blocks and unclosed `BEGIN` tails.
pub fn redact_pem(input: &str) -> String {
    const BEGIN_MARKER: &str = "-----BEGIN ";
    const END_MARKER: &str = "-----END ";

    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find(BEGIN_MARKER) {
        out.push_str(&rest[..start]);
        out.push_str(REDACTED_PEM);
        let after_begin = &rest[start + BEGIN_MARKER.len()..];
        if let Some(end_rel) = after_begin.find(END_MARKER) {
            let after_end_marker = &after_begin[end_rel + END_MARKER.len()..];
            if let Some(close_rel) = after_end_marker.find("-----") {
                rest = &after_end_marker[close_rel + 5..];
                continue;
            }
        }
        return out;
    }
    out.push_str(rest);
    out
}
