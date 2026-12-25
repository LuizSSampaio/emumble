//! Non-blocking bounded-channel file logger and Unix permission hardening.

use std::fs::{DirBuilder, File, OpenOptions};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};

use tracing_subscriber::fmt::MakeWriter;

use super::LOG_FILE_NAME;

/// Bounded capacity of the background file-log channel.
const LOG_CHANNEL_CAPACITY: usize = 4096;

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

    pub(super) fn shutdown(&mut self) {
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
