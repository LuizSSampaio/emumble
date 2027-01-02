//! Windows Graphics Capture (WGC) [`ScreenCaptureHal`] implementation.

mod enum_windows;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use emumble_core::error::EmumbleError;
use emumble_core::lock_unpoisoned;
use tokio::sync::mpsc;
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{
    Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
    ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::core::{IInspectable, Interface};

use self::enum_windows::{WgcTarget, enumerate_wgc_sources, resolve_wgc_target};
use super::WgcConfig;
use super::d3d11::{D3d11StagingReadback, WinRtApartmentGuard};
use crate::capture::convert::raw_bgra_to_thumbnail;
use crate::hal::{ActiveCaptureSession, CaptureSessionEvent, ScreenCaptureHal};
use crate::platform::ScreenCaptureBackendKind;
use crate::platform::session::{
    BgraFrameEmitter, THUMB_MAX_HEIGHT, THUMB_MAX_WIDTH, ThreadedCaptureSession, spawn_with_ready,
};
use crate::traits::{
    CaptureSourceInfo, CapturedVideoFrame, MediaError, PixelFormat, ScreenCaptureConfig,
    ThumbnailPreview, validate_non_empty_id,
};

/// Windows Graphics Capture [`ScreenCaptureHal`] implementation.
#[derive(Debug, Clone, Default)]
pub struct WgcScreenCaptureHal {
    config: WgcConfig,
}

impl WgcScreenCaptureHal {
    /// Creates a new Windows Graphics Capture HAL.
    pub fn new(config: WgcConfig) -> Self {
        Self { config }
    }

    /// Returns the WGC configuration.
    pub fn config(&self) -> &WgcConfig {
        &self.config
    }
}

impl ScreenCaptureHal for WgcScreenCaptureHal {
    fn backend_kind(&self) -> ScreenCaptureBackendKind {
        ScreenCaptureBackendKind::WindowsGraphicsCapture
    }

    fn enumerate_sources(&self) -> Result<Vec<CaptureSourceInfo>, EmumbleError> {
        ensure_wgc_supported()?;
        enumerate_wgc_sources()
    }

    fn grab_thumbnail(&self, source_id: &str) -> Result<Option<ThumbnailPreview>, EmumbleError> {
        validate_non_empty_id("source_id", source_id)?;
        ensure_wgc_supported()?;
        let target = resolve_wgc_target(source_id)?;
        grab_wgc_thumbnail(target, self.config, THUMB_MAX_WIDTH, THUMB_MAX_HEIGHT)
    }

    fn start_session(
        &self,
        config: &ScreenCaptureConfig,
        frame_tx: mpsc::Sender<CapturedVideoFrame>,
        event_tx: mpsc::Sender<CaptureSessionEvent>,
    ) -> Result<Box<dyn ActiveCaptureSession>, EmumbleError> {
        config.validate()?;
        ensure_wgc_supported()?;
        let target = resolve_wgc_target(&config.source_id)?;

        let stop = Arc::new(AtomicBool::new(false));
        let mut wgc_cfg = self.config;
        let include_cursor = config.include_cursor && wgc_cfg.include_cursor;
        wgc_cfg.include_cursor = include_cursor;

        let params = WgcLoopParams {
            target,
            source_id: config.source_id.clone(),
            target_fps: config.target_fps,
            include_cursor,
            wgc_cfg,
            frame_tx,
            event_tx,
            stop: Arc::clone(&stop),
        };

        let ((), thread) =
            spawn_with_ready("emumble-wgc-capture", "wgc worker", move |ready_tx| {
                run_wgc_worker(params, ready_tx);
            })?;

        Ok(Box::new(ThreadedCaptureSession::new(
            config.source_id.clone(),
            stop,
            thread,
        )))
    }
}

fn ensure_wgc_supported() -> Result<(), EmumbleError> {
    let supported = GraphicsCaptureSession::IsSupported().map_err(|err| {
        MediaError::BackendUnavailable(format!("WGC IsSupported query failed: {err}"))
    })?;
    if !supported {
        return Err(MediaError::BackendUnavailable(
            "Windows Graphics Capture is not supported on this host".to_owned(),
        )
        .into());
    }
    Ok(())
}

struct SignalPair {
    ready: Mutex<bool>,
    cv: Condvar,
}

impl SignalPair {
    fn new() -> Self {
        Self {
            ready: Mutex::new(false),
            cv: Condvar::new(),
        }
    }

    fn notify(&self) {
        let mut guard = lock_unpoisoned(&self.ready);
        *guard = true;
        self.cv.notify_all();
    }

    fn wait_timeout(&self, dur: Duration) {
        let mut guard = lock_unpoisoned(&self.ready);
        if !*guard {
            guard = self
                .cv
                .wait_timeout(guard, dur)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
        *guard = false;
    }
}

struct CaptureFrameGuard(Direct3D11CaptureFrame);

impl Drop for CaptureFrameGuard {
    fn drop(&mut self) {
        let _ = self.0.Close();
    }
}

struct WgcCaptureRuntime {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    winrt_device: IDirect3DDevice,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    item: GraphicsCaptureItem,
    pool_size: windows::Graphics::SizeInt32,
    readback: D3d11StagingReadback,
    signal: Arc<SignalPair>,
    item_closed: Arc<AtomicBool>,
    frame_token: i64,
    closed_token: i64,
}

impl WgcCaptureRuntime {
    fn open(target: WgcTarget, cfg: WgcConfig, include_cursor: bool) -> Result<Self, EmumbleError> {
        let mut device: Option<ID3D11Device> = None;
        let mut context: Option<ID3D11DeviceContext> = None;
        // SAFETY: creates a BGRA-capable D3D11 hardware device.
        unsafe {
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                Default::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
        }
        .map_err(|e| {
            MediaError::BackendUnavailable(format!("WGC D3D11CreateDevice failed: {e}"))
        })?;

        let device = device
            .ok_or_else(|| MediaError::BackendUnavailable("null WGC ID3D11Device".to_owned()))?;
        let context = context.ok_or_else(|| {
            MediaError::BackendUnavailable("null WGC ID3D11DeviceContext".to_owned())
        })?;
        let dxgi_device: IDXGIDevice = device
            .cast()
            .map_err(|e| MediaError::BackendUnavailable(format!("IDXGIDevice cast failed: {e}")))?;
        // SAFETY: creates WinRT IDirect3DDevice wrapper over DXGI device.
        let winrt_insp =
            unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi_device) }.map_err(|e| {
                MediaError::BackendUnavailable(format!("CreateDirect3D11Device failed: {e}"))
            })?;
        let winrt_device: IDirect3DDevice = winrt_insp.cast().map_err(|e| {
            MediaError::BackendUnavailable(format!("IDirect3DDevice cast failed: {e}"))
        })?;

        let interop: IGraphicsCaptureItemInterop = windows::core::factory::<
            GraphicsCaptureItem,
            IGraphicsCaptureItemInterop,
        >()
        .map_err(|e| {
            MediaError::BackendUnavailable(format!("IGraphicsCaptureItemInterop unavailable: {e}"))
        })?;
        // SAFETY: creates GraphicsCaptureItem from a validated HWND or HMONITOR.
        let item: GraphicsCaptureItem = unsafe {
            match (target.as_hmonitor(), target.as_hwnd()) {
                (Some(hmon), _) => interop.CreateForMonitor(hmon),
                (_, Some(hwnd)) => interop.CreateForWindow(hwnd),
                (None, None) => unreachable!("WgcTarget is either Monitor or Window"),
            }
        }
        .map_err(|e| MediaError::SourceNotFound(format!("WGC CreateForTarget failed: {e}")))?;

        let pool_size = item
            .Size()
            .map_err(|e| MediaError::BackendUnavailable(format!("WGC item Size failed: {e}")))?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &winrt_device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            pool_size,
        )
        .map_err(|e| {
            MediaError::BackendUnavailable(format!("WGC CreateFreeThreaded failed: {e}"))
        })?;

        let session = pool.CreateCaptureSession(&item).map_err(|e| {
            MediaError::BackendUnavailable(format!("WGC CreateCaptureSession failed: {e}"))
        })?;
        let _ = session.SetIsCursorCaptureEnabled(include_cursor);
        let _ = session.SetIsBorderRequired(cfg.draw_border);

        let signal = Arc::new(SignalPair::new());
        let item_closed = Arc::new(AtomicBool::new(false));
        let sig_frame = Arc::clone(&signal);
        let frame_token = pool
            .FrameArrived(
                &TypedEventHandler::<Direct3D11CaptureFramePool, IInspectable>::new(move |_, _| {
                    sig_frame.notify();
                    Ok(())
                }),
            )
            .map_err(|e| {
                MediaError::BackendUnavailable(format!("WGC FrameArrived sub failed: {e}"))
            })?;

        let closed_flag = Arc::clone(&item_closed);
        let sig_close = Arc::clone(&signal);
        let closed_token = item
            .Closed(
                &TypedEventHandler::<GraphicsCaptureItem, IInspectable>::new(move |_, _| {
                    closed_flag.store(true, Ordering::Release);
                    sig_close.notify();
                    Ok(())
                }),
            )
            .map_err(|e| MediaError::BackendUnavailable(format!("WGC Closed sub failed: {e}")))?;

        session
            .StartCapture()
            .map_err(|e| MediaError::BackendUnavailable(format!("WGC StartCapture failed: {e}")))?;

        Ok(Self {
            device,
            context,
            winrt_device,
            pool,
            session,
            item,
            pool_size,
            readback: D3d11StagingReadback::default(),
            signal,
            item_closed,
            frame_token,
            closed_token,
        })
    }

    fn try_read_frame(&mut self) -> Result<Option<(u32, u32, Vec<u8>)>, EmumbleError> {
        let Ok(raw_frame) = self.pool.TryGetNextFrame() else {
            return Ok(None);
        };
        let frame = CaptureFrameGuard(raw_frame);
        let content_size = frame
            .0
            .ContentSize()
            .map_err(|e| MediaError::BackendUnavailable(format!("WGC ContentSize failed: {e}")))?;
        if content_size.Width <= 0 || content_size.Height <= 0 {
            return Ok(None);
        }
        if content_size != self.pool_size {
            self.pool_size = content_size;
            self.pool
                .Recreate(
                    &self.winrt_device,
                    DirectXPixelFormat::B8G8R8A8UIntNormalized,
                    2,
                    content_size,
                )
                .map_err(|e| MediaError::BackendUnavailable(format!("WGC Recreate failed: {e}")))?;
        }

        let surface = frame
            .0
            .Surface()
            .map_err(|e| MediaError::BackendUnavailable(format!("WGC Surface failed: {e}")))?;
        let access: IDirect3DDxgiInterfaceAccess = surface.cast().map_err(|e| {
            MediaError::BackendUnavailable(format!("WGC DxgiInterfaceAccess cast failed: {e}"))
        })?;
        // SAFETY: retrieves underlying ID3D11Texture2D from the WGC Direct3DSurface.
        let src_tex: ID3D11Texture2D = unsafe { access.GetInterface() }.map_err(|e| {
            MediaError::BackendUnavailable(format!("WGC GetInterface<ID3D11Texture2D> failed: {e}"))
        })?;

        self.readback.copy_and_read_bgra(
            &self.device,
            &self.context,
            &src_tex,
            Some((content_size.Width as u32, content_size.Height as u32)),
            false,
        )
    }
}

impl Drop for WgcCaptureRuntime {
    fn drop(&mut self) {
        let _ = self.pool.RemoveFrameArrived(self.frame_token);
        let _ = self.item.RemoveClosed(self.closed_token);
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

fn grab_wgc_thumbnail(
    target: WgcTarget,
    wgc_cfg: WgcConfig,
    max_w: u32,
    max_h: u32,
) -> Result<Option<ThumbnailPreview>, EmumbleError> {
    let _winrt = WinRtApartmentGuard::init_mta()?;
    let mut ctx = WgcCaptureRuntime::open(target, wgc_cfg, wgc_cfg.include_cursor)?;
    let deadline = std::time::Instant::now() + Duration::from_millis(1500);
    while std::time::Instant::now() < deadline {
        if ctx.item_closed.load(Ordering::Acquire) {
            return Ok(None);
        }
        if let Some((w, h, bgra)) = ctx.try_read_frame()? {
            let stride = PixelFormat::Bgra8.min_row_stride(w)?;
            let preview = raw_bgra_to_thumbnail(&bgra, w, h, stride, max_w, max_h)?;
            return Ok(Some(preview));
        }
        ctx.signal.wait_timeout(Duration::from_millis(50));
    }
    Ok(None)
}

struct WgcLoopParams {
    target: WgcTarget,
    source_id: String,
    target_fps: u32,
    include_cursor: bool,
    wgc_cfg: WgcConfig,
    frame_tx: mpsc::Sender<CapturedVideoFrame>,
    event_tx: mpsc::Sender<CaptureSessionEvent>,
    stop: Arc<AtomicBool>,
}

fn run_wgc_worker(
    params: WgcLoopParams,
    ready_tx: std::sync::mpsc::SyncSender<Result<(), String>>,
) {
    let _winrt = match WinRtApartmentGuard::init_mta() {
        Ok(g) => g,
        Err(e) => {
            let _ = ready_tx.send(Err(e.to_string()));
            return;
        }
    };
    let mut runtime =
        match WgcCaptureRuntime::open(params.target, params.wgc_cfg, params.include_cursor) {
            Ok(rt) => rt,
            Err(e) => {
                let _ = ready_tx.send(Err(e.to_string()));
                return;
            }
        };
    let init_dims = (
        runtime.pool_size.Width.max(1) as u32,
        runtime.pool_size.Height.max(1) as u32,
    );
    let mut last_dims = Some(init_dims);
    let _ = params.event_tx.try_send(CaptureSessionEvent::Resized {
        width: init_dims.0,
        height: init_dims.1,
    });
    if ready_tx.send(Ok(())).is_err() {
        return;
    }

    let wait_dur = Duration::from_millis((1000 / params.target_fps.max(1)).clamp(5, 50) as u64);
    while !params.stop.load(Ordering::Acquire) {
        if runtime.item_closed.load(Ordering::Acquire) {
            let _ = params.event_tx.try_send(CaptureSessionEvent::Closed {
                reason: "WGC target closed".to_owned(),
            });
            break;
        }
        match runtime.try_read_frame() {
            Ok(Some((w, h, bgra))) => {
                let mut emitter = BgraFrameEmitter {
                    frame_tx: &params.frame_tx,
                    event_tx: &params.event_tx,
                    source_id: &params.source_id,
                    last_dims: &mut last_dims,
                    cursor_included: params.include_cursor,
                };
                let _ = emitter.emit(w, h, bgra, 0);
            }
            Ok(None) => runtime.signal.wait_timeout(wait_dur),
            Err(err) => {
                let _ = params.event_tx.try_send(CaptureSessionEvent::Error {
                    reason: err.to_string(),
                });
                break;
            }
        }
    }
}
