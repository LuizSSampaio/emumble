use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use emumble_core::{AppPaths, TargetPlatform, UiWaker};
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

pub(crate) fn isolated_paths(root: &Path) -> AppPaths {
    #[cfg(target_os = "windows")]
    {
        let config_home = root.join("config");
        let data_home = root.join("data");
        AppPaths::resolve_for(TargetPlatform::Windows, move |key| match key {
            "APPDATA" => Some(OsString::from(&config_home)),
            "LOCALAPPDATA" => Some(OsString::from(&data_home)),
            _ => None,
        })
        .expect("resolve isolated Windows AppPaths")
    }

    #[cfg(not(target_os = "windows"))]
    {
        let config_home = root.join("config");
        let data_home = root.join("data");
        let state_home = root.join("state");
        AppPaths::resolve_for(TargetPlatform::Linux, move |key| match key {
            "XDG_CONFIG_HOME" => Some(OsString::from(&config_home)),
            "XDG_DATA_HOME" => Some(OsString::from(&data_home)),
            "XDG_STATE_HOME" => Some(OsString::from(&state_home)),
            _ => None,
        })
        .expect("resolve isolated Linux AppPaths")
    }
}

#[derive(Clone, Default)]
pub(crate) struct SharedBuffer(Arc<std::sync::Mutex<Vec<u8>>>);

impl SharedBuffer {
    pub(crate) fn contents(&self) -> String {
        let guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        String::from_utf8_lossy(&guard).into_owned()
    }
}

pub(crate) struct SharedBufferWriter(Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for SharedBufferWriter {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut guard = self.0.lock().unwrap_or_else(|e| e.into_inner());
        guard.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for SharedBuffer {
    type Writer = SharedBufferWriter;

    fn make_writer(&'a self) -> Self::Writer {
        SharedBufferWriter(Arc::clone(&self.0))
    }
}

#[derive(Default)]
pub(crate) struct CountingWaker(AtomicUsize);

impl CountingWaker {
    pub(crate) fn count(&self) -> usize {
        self.0.load(Ordering::Acquire)
    }
}

impl UiWaker for CountingWaker {
    fn wake(&self) {
        self.0.fetch_add(1, Ordering::Release);
    }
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
