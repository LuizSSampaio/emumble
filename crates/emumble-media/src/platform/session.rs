//! Safe shared helpers for threaded OS sessions, tokio workers, PCM decode, and BGRA packaging.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc as std_mpsc};
use std::thread::{self, JoinHandle};

use emumble_core::error::EmumbleError;
use tokio::sync::{Notify, mpsc};

#[cfg(target_os = "windows")]
use crate::hal::ActiveLoopbackSession;
use crate::hal::{ActiveCaptureSession, CaptureSessionEvent};
use crate::traits::{CapturedVideoFrame, MediaError, PixelFormat, VideoFrameMeta};

pub(crate) const THUMB_MAX_WIDTH: u32 = 320;
pub(crate) const THUMB_MAX_HEIGHT: u32 = 180;

/// Owned handle to a background thread running a private `current_thread` tokio loop.
pub(crate) struct TokioWorkerThread {
    stop_flag: Arc<AtomicBool>,
    stop_notify: Arc<Notify>,
    config_notify: Arc<Notify>,
    handle: Option<JoinHandle<()>>,
}

impl TokioWorkerThread {
    /// Spawns a named worker thread receiving `(stop_flag, stop_notify, config_notify)`.
    pub(crate) fn spawn<F>(name: &str, body: F) -> std::io::Result<Self>
    where
        F: FnOnce(Arc<AtomicBool>, Arc<Notify>, Arc<Notify>) + Send + 'static,
    {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_notify = Arc::new(Notify::new());
        let config_notify = Arc::new(Notify::new());
        let sf = Arc::clone(&stop_flag);
        let sn = Arc::clone(&stop_notify);
        let cn = Arc::clone(&config_notify);
        let handle = thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || body(sf, sn, cn))?;
        Ok(Self {
            stop_flag,
            stop_notify,
            config_notify,
            handle: Some(handle),
        })
    }

    pub(crate) fn notify_config_updated(&self) {
        self.config_notify.notify_one();
    }

    pub(crate) fn stop_and_join(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        self.stop_notify.notify_one();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for TokioWorkerThread {
    fn drop(&mut self) {
        self.stop_and_join();
    }
}

/// Spawns a named worker thread and waits for its startup readiness result.
pub(crate) fn spawn_with_ready<T, F>(
    thread_name: &str,
    label: &str,
    run: F,
) -> Result<(T, JoinHandle<()>), EmumbleError>
where
    T: Send + 'static,
    F: FnOnce(std_mpsc::SyncSender<Result<T, String>>) + Send + 'static,
{
    let (ready_tx, ready_rx) = std_mpsc::sync_channel(1);
    let handle = thread::Builder::new()
        .name(thread_name.to_owned())
        .spawn(move || run(ready_tx))
        .map_err(|err| MediaError::BackendUnavailable(format!("{label} spawn failed: {err}")))?;
    match ready_rx.recv() {
        Ok(Ok(info)) => Ok((info, handle)),
        Ok(Err(msg)) => {
            let _ = handle.join();
            Err(MediaError::BackendUnavailable(msg).into())
        }
        Err(_) => {
            let _ = handle.join();
            Err(
                MediaError::BackendUnavailable(format!("{label} thread exited during startup"))
                    .into(),
            )
        }
    }
}

/// Generic [`ActiveCaptureSession`] backed by a stop flag and worker thread join handle.
pub(crate) struct ThreadedCaptureSession {
    source_id: String,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl ThreadedCaptureSession {
    pub(crate) fn new(source_id: String, stop: Arc<AtomicBool>, thread: JoinHandle<()>) -> Self {
        Self {
            source_id,
            stop,
            thread: Some(thread),
        }
    }
}

impl ActiveCaptureSession for ThreadedCaptureSession {
    fn source_id(&self) -> &str {
        &self.source_id
    }
}

impl Drop for ThreadedCaptureSession {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

/// Generic [`ActiveLoopbackSession`] backed by a stop flag and worker thread join handle.
#[cfg(target_os = "windows")]
pub(crate) struct ThreadedLoopbackSession {
    device_id: String,
    sample_rate_hz: u32,
    channels: u16,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

#[cfg(target_os = "windows")]
impl ThreadedLoopbackSession {
    pub(crate) fn new(
        device_id: String,
        sample_rate_hz: u32,
        channels: u16,
        stop: Arc<AtomicBool>,
        thread: JoinHandle<()>,
    ) -> Self {
        Self {
            device_id,
            sample_rate_hz,
            channels,
            stop,
            thread: Some(thread),
        }
    }
}

#[cfg(target_os = "windows")]
impl ActiveLoopbackSession for ThreadedLoopbackSession {
    fn device_id(&self) -> &str {
        &self.device_id
    }

    fn sample_rate_hz(&self) -> u32 {
        self.sample_rate_hz
    }

    fn channels(&self) -> u16 {
        self.channels
    }
}

#[cfg(target_os = "windows")]
impl Drop for ThreadedLoopbackSession {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

/// Decodes tightly packed little-endian `f32` PCM bytes into a `Vec<f32>`.
#[cfg(any(target_os = "linux", target_os = "windows"))]
pub(crate) fn decode_f32le_bytes(bytes: &[u8]) -> Vec<f32> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|chunk| f32::from_le_bytes(*chunk))
        .collect()
}

/// Destination channels and state for packaging tightly packed `BGRA8` frames.
#[cfg(any(target_os = "linux", target_os = "windows"))]
pub(crate) struct BgraFrameEmitter<'a> {
    pub(crate) frame_tx: &'a mpsc::Sender<CapturedVideoFrame>,
    pub(crate) event_tx: &'a mpsc::Sender<CaptureSessionEvent>,
    pub(crate) source_id: &'a str,
    pub(crate) last_dims: &'a mut Option<(u32, u32)>,
    pub(crate) cursor_included: bool,
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
impl BgraFrameEmitter<'_> {
    /// Packages tightly packed `BGRA8` pixels, emits `Resized` on dimension changes, and sends via `try_send`.
    pub(crate) fn emit(&mut self, width: u32, height: u32, bgra: Vec<u8>, pts_us: u64) -> bool {
        if *self.last_dims != Some((width, height)) {
            *self.last_dims = Some((width, height));
            let _ = self
                .event_tx
                .try_send(CaptureSessionEvent::Resized { width, height });
        }
        let Ok(stride) = PixelFormat::Bgra8.min_row_stride(width) else {
            return true;
        };
        let Ok(meta) = VideoFrameMeta::new(width, height, stride, PixelFormat::Bgra8, pts_us)
        else {
            return true;
        };
        let Ok(frame) =
            CapturedVideoFrame::new(meta, Arc::from(bgra), self.cursor_included, self.source_id)
        else {
            return true;
        };
        !matches!(
            self.frame_tx.try_send(frame),
            Err(mpsc::error::TrySendError::Closed(_))
        )
    }
}

/// Alpha-blends a premultiplied `BGRA` source pixel onto a `BGRA8` destination pixel.
#[cfg(any(target_os = "linux", target_os = "windows"))]
#[inline]
pub(crate) fn blend_premultiplied_pixel(
    dst: &mut [u8],
    src_b: u32,
    src_g: u32,
    src_r: u32,
    src_a: u32,
) {
    if src_a == 0 {
        return;
    }
    if src_a == 255 {
        dst[0] = src_b as u8;
        dst[1] = src_g as u8;
        dst[2] = src_r as u8;
        dst[3] = 255;
        return;
    }
    let inv_a = 255 - src_a;
    dst[0] = (src_b + (u32::from(dst[0]) * inv_a + 127) / 255).min(255) as u8;
    dst[1] = (src_g + (u32::from(dst[1]) * inv_a + 127) / 255).min(255) as u8;
    dst[2] = (src_r + (u32::from(dst[2]) * inv_a + 127) / 255).min(255) as u8;
    dst[3] = 255;
}
