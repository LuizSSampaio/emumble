use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use emumble_app::logging;
use emumble_core::error::EmumbleError;
use tempfile::TempDir;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::MakeWriter;

// ---------------------------------------------------------------------------
// Tracing Capture & Logging Adapters
// ---------------------------------------------------------------------------

#[derive(Clone, Default)]
pub struct CaptureLogSink {
    buf: Arc<Mutex<Vec<u8>>>,
}

impl CaptureLogSink {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn contents(&self) -> String {
        let guard = self.buf.lock().expect("capture log mutex poisoned");
        String::from_utf8_lossy(&guard).into_owned()
    }
}

pub struct CaptureLogGuard<'a>(MutexGuard<'a, Vec<u8>>);

impl Write for CaptureLogGuard<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for CaptureLogSink {
    type Writer = CaptureLogGuard<'a>;

    fn make_writer(&'a self) -> Self::Writer {
        CaptureLogGuard(self.buf.lock().expect("capture log mutex poisoned"))
    }
}

pub fn with_captured_tracing<F, R>(filter_directive: &str, f: F) -> (R, String)
where
    F: FnOnce() -> R,
{
    let sink = CaptureLogSink::new();
    let filter = EnvFilter::try_new(filter_directive).unwrap_or_else(|_| EnvFilter::new("info"));
    let subscriber = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(sink.clone())
        .with_ansi(false)
        .finish();
    let out = tracing::subscriber::with_default(subscriber, f);
    (out, sink.contents())
}

pub fn parse_env_filter_strict(
    directive: &str,
) -> Result<EnvFilter, tracing_subscriber::filter::ParseError> {
    EnvFilter::try_new(directive)
}

pub fn parse_env_filter_safe_fallback(directive: &str) -> EnvFilter {
    EnvFilter::try_new(directive).unwrap_or_else(|_| EnvFilter::new("info"))
}

pub type LoggingGuardBox = logging::LogGuard;

pub fn init_logging_for_dir(logs_dir: &Path) -> Result<Option<LoggingGuardBox>, EmumbleError> {
    let guard = logging::init_logging(Some(logs_dir));
    Ok(Some(guard))
}

pub fn init_logging_with_directive(
    logs_dir: &Path,
    directive: &str,
) -> Result<Option<LoggingGuardBox>, EmumbleError> {
    let _ = logging::build_env_filter(Some(directive));
    init_logging_for_dir(logs_dir)
}

struct SharedProcessLogging {
    _temp_dir: TempDir,
    logs_dir: PathBuf,
    _guard: Mutex<Option<LoggingGuardBox>>,
}

static SHARED_LOGGING: OnceLock<SharedProcessLogging> = OnceLock::new();

pub fn ensure_shared_process_logging() -> &'static Path {
    let state = SHARED_LOGGING.get_or_init(|| {
        let dir = TempDir::new().expect("create shared log temp dir");
        let logs_dir = dir.path().join("logs");
        fs::create_dir_all(&logs_dir).expect("create shared logs dir");
        let guard = init_logging_for_dir(&logs_dir).ok().flatten();
        SharedProcessLogging {
            _temp_dir: dir,
            logs_dir,
            _guard: Mutex::new(guard),
        }
    });
    &state.logs_dir
}
