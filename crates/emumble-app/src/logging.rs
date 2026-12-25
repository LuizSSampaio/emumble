//! Structured `tracing` initialization, non-blocking file logging, and secret redaction helpers.

use std::io::{self, IsTerminal};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use tracing_subscriber::util::SubscriberInitExt;

mod file_writer;
mod filter;
mod redaction;

pub use file_writer::{
    FileWriterHandle, NonBlockingFileMakeWriter, NonBlockingFileWriter, open_log_file,
    start_file_writer,
};
pub use filter::{build_env_filter, build_subscriber};
pub use redaction::{Redacted, redact_opt, redact_pem, redact_secret, redact_url};

/// Default log filter when `RUST_LOG` is unset, empty, or malformed.
pub const DEFAULT_LOG_FILTER: &str = "info,emumble=debug,emumble_app=debug";

/// Log file name created inside the configured `logs_dir`.
pub const LOG_FILE_NAME: &str = "emumble.log";

/// Canonical placeholder substituted for redacted secrets (matches `emumble-core`).
pub const REDACTED: &str = "[REDACTED]";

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
    let (env_spec, env_warning) = filter::read_rust_log_env();
    if let Some(warning) = env_warning {
        warnings.push(warning);
    }

    let (env_filter, filter_warning) = build_env_filter(env_spec.as_deref());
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
    let subscriber = build_subscriber(env_filter, io::stderr, stderr_ansi, file_make_writer);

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
