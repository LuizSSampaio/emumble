use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use emumble_app::bridge::BridgeHandle;
use emumble_core::{AppEvent, ServerEndpointKey, TrustedServerCertSummary, UiWaker};
use tracing_subscriber::fmt::MakeWriter;

pub(crate) const TEST_WAIT_TIMEOUT: Duration = Duration::from_secs(3);

pub(crate) struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    pub(crate) fn new(prefix: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let pid = std::process::id();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("{prefix}-{pid}-{nanos}-{seq}"));
        fs::create_dir_all(&path).expect("create isolated test temp dir");
        Self { path }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

#[derive(Clone, Default)]
pub(crate) struct SharedBuffer(Arc<Mutex<Vec<u8>>>);

impl SharedBuffer {
    pub(crate) fn contents(&self) -> String {
        let guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        String::from_utf8_lossy(&guard).into_owned()
    }
}

pub(crate) struct SharedBufferWriter(Arc<Mutex<Vec<u8>>>);

impl Write for SharedBufferWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        guard.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for SharedBuffer {
    type Writer = SharedBufferWriter;

    fn make_writer(&'a self) -> Self::Writer {
        SharedBufferWriter(Arc::clone(&self.0))
    }
}

pub(crate) struct CountingWaker {
    count: AtomicUsize,
    notify: Mutex<usize>,
    cvar: Condvar,
}

impl CountingWaker {
    pub(crate) fn new() -> Self {
        Self {
            count: AtomicUsize::new(0),
            notify: Mutex::new(0),
            cvar: Condvar::new(),
        }
    }

    pub(crate) fn count(&self) -> usize {
        self.count.load(Ordering::Acquire)
    }

    pub(crate) fn wait_for_at_least(&self, target: usize, timeout: Duration) -> bool {
        let guard = self.notify.lock().unwrap_or_else(|e| e.into_inner());
        let (guard, _) = self
            .cvar
            .wait_timeout_while(guard, timeout, |val| *val < target)
            .unwrap_or_else(|e| e.into_inner());
        *guard >= target
    }
}

impl UiWaker for CountingWaker {
    fn wake(&self) {
        self.count.fetch_add(1, Ordering::Release);
        let mut guard = self.notify.lock().unwrap_or_else(|e| e.into_inner());
        *guard += 1;
        self.cvar.notify_all();
    }
}

pub(crate) fn sample_endpoint() -> ServerEndpointKey {
    ServerEndpointKey::new("Voice.Example.COM", 64738).expect("valid endpoint")
}

pub(crate) fn sample_cert(sha256_hex: &str) -> TrustedServerCertSummary {
    TrustedServerCertSummary {
        sha256_hex: sha256_hex.to_owned(),
        sha1_hex: Some("aabbccdd".to_owned()),
        subject: Some("CN=voice.example.com".to_owned()),
        issuer: Some("CN=voice.example.com".to_owned()),
        valid_from: Some("2026-01-01T00:00:00Z".to_owned()),
        valid_until: Some("2027-01-01T00:00:00Z".to_owned()),
    }
}

pub(crate) fn wait_for_raw_events(
    handle: &BridgeHandle,
    min_count: usize,
    timeout: Duration,
) -> Vec<AppEvent> {
    let deadline = Instant::now() + timeout;
    let mut collected = Vec::new();
    while collected.len() < min_count && Instant::now() < deadline {
        let batch = handle.drain_raw();
        if batch.is_empty() {
            thread::sleep(Duration::from_millis(5));
        } else {
            collected.extend(batch);
        }
    }
    collected
}

pub(crate) fn wait_until(timeout: Duration, mut pred: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if pred() {
            return true;
        }
        thread::sleep(Duration::from_millis(5));
    }
    pred()
}
