//! Windows DXGI Desktop Duplication [`ScreenCaptureHal`] implementation.

mod cursor;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use emumble_core::error::EmumbleError;
use tokio::sync::mpsc;
use tracing::{debug, warn};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION, D3D11CreateDevice, ID3D11Device,
    ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_INVALID_CALL, DXGI_ERROR_WAIT_TIMEOUT,
    DXGI_OUTDUPL_FRAME_INFO, IDXGIAdapter1, IDXGIFactory1, IDXGIOutput1, IDXGIOutputDuplication,
    IDXGIResource,
};
use windows::core::Interface;

use self::cursor::DxgiPointerState;
use super::d3d11::{ComMtaGuard, D3d11StagingReadback};
use super::{DXGI_MONITOR_PREFIX, DxgiDuplicationConfig};
use crate::capture::convert::raw_bgra_to_thumbnail;
use crate::hal::{ActiveCaptureSession, CaptureSessionEvent, ScreenCaptureHal};
use crate::platform::ScreenCaptureBackendKind;
use crate::platform::session::{
    BgraFrameEmitter, THUMB_MAX_HEIGHT, THUMB_MAX_WIDTH, ThreadedCaptureSession, spawn_with_ready,
};
use crate::traits::{
    CaptureSourceInfo, CaptureSourceKind, CapturedVideoFrame, MediaError, PixelFormat,
    ScreenCaptureConfig, ThumbnailPreview, VideoFrameMeta, validate_non_empty_id,
};

const MAX_ACCESS_LOST_RETRIES: usize = 8;

/// DXGI Desktop Duplication [`ScreenCaptureHal`] implementation.
#[derive(Debug, Clone, Default)]
pub struct DxgiScreenCaptureHal {
    config: DxgiDuplicationConfig,
}

impl DxgiScreenCaptureHal {
    /// Creates a new DXGI Desktop Duplication HAL.
    pub fn new(config: DxgiDuplicationConfig) -> Self {
        Self { config }
    }

    /// Returns the DXGI Desktop Duplication configuration.
    pub fn config(&self) -> &DxgiDuplicationConfig {
        &self.config
    }
}

impl ScreenCaptureHal for DxgiScreenCaptureHal {
    fn backend_kind(&self) -> ScreenCaptureBackendKind {
        ScreenCaptureBackendKind::DxgiDesktopDuplication
    }

    fn enumerate_sources(&self) -> Result<Vec<CaptureSourceInfo>, EmumbleError> {
        enumerate_dxgi_monitors()
    }

    fn grab_thumbnail(&self, source_id: &str) -> Result<Option<ThumbnailPreview>, EmumbleError> {
        validate_non_empty_id("source_id", source_id)?;
        let (adapter_idx, output_idx) = parse_dxgi_source_id(source_id)?;
        let _com = ComMtaGuard::init_mta()?;
        let mut dupl = DxgiDuplicator::open(adapter_idx, output_idx)?;
        for _ in 0..8 {
            match dupl.acquire_frame(100, self.config.include_cursor)? {
                DxgiAcquireOutcome::Frame {
                    bgra,
                    width,
                    height,
                } => {
                    let stride = PixelFormat::Bgra8.min_row_stride(width)?;
                    let preview = raw_bgra_to_thumbnail(
                        &bgra,
                        width,
                        height,
                        stride,
                        THUMB_MAX_WIDTH,
                        THUMB_MAX_HEIGHT,
                    )?;
                    return Ok(Some(preview));
                }
                DxgiAcquireOutcome::Timeout => continue,
                DxgiAcquireOutcome::AccessLost => return Ok(None),
            }
        }
        Ok(None)
    }

    fn start_session(
        &self,
        config: &ScreenCaptureConfig,
        frame_tx: mpsc::Sender<CapturedVideoFrame>,
        event_tx: mpsc::Sender<CaptureSessionEvent>,
    ) -> Result<Box<dyn ActiveCaptureSession>, EmumbleError> {
        config.validate()?;
        let (adapter_idx, output_idx) = parse_dxgi_source_id(&config.source_id)?;
        let stop = Arc::new(AtomicBool::new(false));
        let params = DxgiLoopParams {
            adapter_idx,
            output_idx,
            source_id: config.source_id.clone(),
            target_fps: config.target_fps,
            include_cursor: config.include_cursor && self.config.include_cursor,
            dxgi_cfg: self.config,
            frame_tx,
            event_tx,
            stop: Arc::clone(&stop),
        };

        let ((), thread) =
            spawn_with_ready("emumble-dxgi-capture", "dxgi worker", move |ready_tx| {
                run_dxgi_worker(params, ready_tx);
            })?;

        Ok(Box::new(ThreadedCaptureSession::new(
            config.source_id.clone(),
            stop,
            thread,
        )))
    }
}

struct DxgiLoopParams {
    adapter_idx: u32,
    output_idx: u32,
    source_id: String,
    target_fps: u32,
    include_cursor: bool,
    dxgi_cfg: DxgiDuplicationConfig,
    frame_tx: mpsc::Sender<CapturedVideoFrame>,
    event_tx: mpsc::Sender<CaptureSessionEvent>,
    stop: Arc<AtomicBool>,
}

fn run_dxgi_worker(
    params: DxgiLoopParams,
    ready_tx: std::sync::mpsc::SyncSender<Result<(), String>>,
) {
    let _com = match ComMtaGuard::init_mta() {
        Ok(guard) => guard,
        Err(err) => {
            let _ = ready_tx.send(Err(err.to_string()));
            return;
        }
    };
    let mut dupl = match DxgiDuplicator::open(params.adapter_idx, params.output_idx) {
        Ok(d) => d,
        Err(err) => {
            let _ = ready_tx.send(Err(err.to_string()));
            return;
        }
    };
    if ready_tx.send(Ok(())).is_err() {
        return;
    }

    let timeout_ms = (1000 / params.target_fps.max(1)).clamp(4, 100);
    let mut last_dims: Option<(u32, u32)> = None;
    let mut last_frame: Option<CapturedVideoFrame> = None;

    while !params.stop.load(Ordering::Acquire) {
        match dupl.acquire_frame(timeout_ms, params.include_cursor) {
            Ok(DxgiAcquireOutcome::Frame {
                bgra,
                width,
                height,
            }) => {
                if let Ok(stride) = PixelFormat::Bgra8.min_row_stride(width)
                    && let Ok(meta) =
                        VideoFrameMeta::new(width, height, stride, PixelFormat::Bgra8, 0)
                    && let Ok(frame) = CapturedVideoFrame::new(
                        meta,
                        Arc::from(bgra.clone()),
                        params.include_cursor,
                        &params.source_id,
                    )
                {
                    last_frame = Some(frame);
                }
                let mut emitter = BgraFrameEmitter {
                    frame_tx: &params.frame_tx,
                    event_tx: &params.event_tx,
                    source_id: &params.source_id,
                    last_dims: &mut last_dims,
                    cursor_included: params.include_cursor,
                };
                let _ = emitter.emit(width, height, bgra, 0);
            }
            Ok(DxgiAcquireOutcome::Timeout) => {
                if params.dxgi_cfg.re_pace_last_frame_on_timeout
                    && let Some(cached) = &last_frame
                {
                    let _ = params.frame_tx.try_send(cached.clone());
                }
            }
            Ok(DxgiAcquireOutcome::AccessLost) => {
                let _ = params.event_tx.try_send(CaptureSessionEvent::AccessLost {
                    reason: "DXGI desktop duplication access lost".to_owned(),
                });
                if !params.dxgi_cfg.auto_recover_on_access_lost {
                    break;
                }
                if !recover_duplication(&mut dupl, &last_frame, &params.frame_tx, &params.stop) {
                    let _ = params.event_tx.try_send(CaptureSessionEvent::Error {
                        reason: "DXGI duplication recovery exhausted".to_owned(),
                    });
                    break;
                }
            }
            Err(err) => {
                warn!(error = %err, "dxgi capture error");
                let _ = params.event_tx.try_send(CaptureSessionEvent::Error {
                    reason: err.to_string(),
                });
                break;
            }
        }
    }
}

fn recover_duplication(
    dupl: &mut DxgiDuplicator,
    last_frame: &Option<CapturedVideoFrame>,
    frame_tx: &mpsc::Sender<CapturedVideoFrame>,
    stop: &AtomicBool,
) -> bool {
    for attempt in 1..=MAX_ACCESS_LOST_RETRIES {
        if stop.load(Ordering::Acquire) {
            return false;
        }
        if let Some(cached) = last_frame {
            let _ = frame_tx.try_send(cached.clone());
        }
        std::thread::sleep(Duration::from_millis((50 * attempt as u64).min(400)));
        match dupl.recreate() {
            Ok(()) => {
                debug!(attempt, "dxgi desktop duplication recovered");
                return true;
            }
            Err(err) => {
                debug!(attempt, error = %err, "dxgi duplication recreate retry failed");
            }
        }
    }
    false
}

fn parse_dxgi_source_id(source_id: &str) -> Result<(u32, u32), EmumbleError> {
    let rest = source_id
        .strip_prefix(DXGI_MONITOR_PREFIX)
        .ok_or_else(|| MediaError::SourceNotFound(source_id.to_owned()))?;
    let (a, o) = rest
        .split_once(':')
        .ok_or_else(|| MediaError::SourceNotFound(source_id.to_owned()))?;
    let adapter_idx: u32 = a
        .parse()
        .map_err(|_| MediaError::SourceNotFound(source_id.to_owned()))?;
    let output_idx: u32 = o
        .parse()
        .map_err(|_| MediaError::SourceNotFound(source_id.to_owned()))?;
    Ok((adapter_idx, output_idx))
}

fn enumerate_dxgi_monitors() -> Result<Vec<CaptureSourceInfo>, EmumbleError> {
    let _com = ComMtaGuard::init_mta()?;
    // SAFETY: `CreateDXGIFactory1` creates a COM factory interface safely.
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }
        .map_err(|e| MediaError::BackendUnavailable(format!("CreateDXGIFactory1 failed: {e}")))?;

    let mut sources = Vec::new();
    let mut adapter_idx = 0u32;
    while let Ok(adapter) = unsafe { factory.EnumAdapters1(adapter_idx) } {
        let mut output_idx = 0u32;
        while let Ok(output) = unsafe { adapter.EnumOutputs(output_idx) } {
            if let Ok(desc) = unsafe { output.GetDesc() }
                && desc.AttachedToDesktop.as_bool()
            {
                let rect = desc.DesktopCoordinates;
                let width = (rect.right - rect.left).max(1) as u32;
                let height = (rect.bottom - rect.top).max(1) as u32;
                let end = desc
                    .DeviceName
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(desc.DeviceName.len());
                let name = String::from_utf16_lossy(&desc.DeviceName[..end]);
                let title = if name.trim().is_empty() {
                    format!("Display {adapter_idx}:{output_idx} ({width}x{height})")
                } else {
                    format!("{} ({width}x{height})", name.trim())
                };
                sources.push(CaptureSourceInfo {
                    id: format!("{DXGI_MONITOR_PREFIX}{adapter_idx}:{output_idx}"),
                    title,
                    kind: CaptureSourceKind::Monitor,
                    width,
                    height,
                });
            }
            output_idx += 1;
        }
        adapter_idx += 1;
    }
    Ok(sources)
}

fn create_duplication(
    adapter_idx: u32,
    output_idx: u32,
) -> Result<(ID3D11Device, ID3D11DeviceContext, IDXGIOutputDuplication), EmumbleError> {
    // SAFETY: DXGI factory enumeration.
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }
        .map_err(|e| MediaError::BackendUnavailable(format!("CreateDXGIFactory1 failed: {e}")))?;
    let adapter: IDXGIAdapter1 = unsafe { factory.EnumAdapters1(adapter_idx) }.map_err(|_| {
        MediaError::SourceNotFound(format!("{DXGI_MONITOR_PREFIX}{adapter_idx}:{output_idx}"))
    })?;
    let output = unsafe { adapter.EnumOutputs(output_idx) }.map_err(|_| {
        MediaError::SourceNotFound(format!("{DXGI_MONITOR_PREFIX}{adapter_idx}:{output_idx}"))
    })?;
    let output1: IDXGIOutput1 = output
        .cast()
        .map_err(|e| MediaError::BackendUnavailable(format!("IDXGIOutput1 cast failed: {e}")))?;

    let mut device: Option<ID3D11Device> = None;
    let mut context: Option<ID3D11DeviceContext> = None;
    // SAFETY: creates D3D11 device bound to `adapter`.
    unsafe {
        D3D11CreateDevice(
            &adapter,
            D3D_DRIVER_TYPE_UNKNOWN,
            Default::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )
    }
    .map_err(|e| MediaError::BackendUnavailable(format!("D3D11CreateDevice failed: {e}")))?;

    let device =
        device.ok_or_else(|| MediaError::BackendUnavailable("null ID3D11Device".to_owned()))?;
    let context = context
        .ok_or_else(|| MediaError::BackendUnavailable("null ID3D11DeviceContext".to_owned()))?;
    // SAFETY: duplicates the selected DXGI output on `device`.
    let dupl = unsafe { output1.DuplicateOutput(&device) }
        .map_err(|e| MediaError::BackendUnavailable(format!("DuplicateOutput failed: {e}")))?;
    Ok((device, context, dupl))
}

enum DxgiAcquireOutcome {
    Frame {
        bgra: Vec<u8>,
        width: u32,
        height: u32,
    },
    Timeout,
    AccessLost,
}

struct AcquiredFrameGuard(IDXGIOutputDuplication);

impl Drop for AcquiredFrameGuard {
    fn drop(&mut self) {
        // SAFETY: always pairs with a successful `AcquireNextFrame`.
        unsafe {
            let _ = self.0.ReleaseFrame();
        }
    }
}

struct DxgiDuplicator {
    adapter_idx: u32,
    output_idx: u32,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    dupl: IDXGIOutputDuplication,
    readback: D3d11StagingReadback,
    last_desktop_bgra: Option<(u32, u32, Vec<u8>)>,
    pointer: DxgiPointerState,
}

impl DxgiDuplicator {
    fn open(adapter_idx: u32, output_idx: u32) -> Result<Self, EmumbleError> {
        let (device, context, dupl) = create_duplication(adapter_idx, output_idx)?;
        Ok(Self {
            adapter_idx,
            output_idx,
            device,
            context,
            dupl,
            readback: D3d11StagingReadback::default(),
            last_desktop_bgra: None,
            pointer: DxgiPointerState::default(),
        })
    }

    fn recreate(&mut self) -> Result<(), EmumbleError> {
        self.readback.reset();
        let (device, context, dupl) = create_duplication(self.adapter_idx, self.output_idx)?;
        self.device = device;
        self.context = context;
        self.dupl = dupl;
        Ok(())
    }

    fn acquire_frame(
        &mut self,
        timeout_ms: u32,
        include_cursor: bool,
    ) -> Result<DxgiAcquireOutcome, EmumbleError> {
        let mut frame_info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource: Option<IDXGIResource> = None;

        // SAFETY: `frame_info` and `resource` are valid out pointers for DXGI.
        let acquire_res = unsafe {
            self.dupl
                .AcquireNextFrame(timeout_ms, &mut frame_info, &mut resource)
        };
        if let Err(err) = acquire_res {
            let code = err.code();
            if code == DXGI_ERROR_WAIT_TIMEOUT {
                return Ok(DxgiAcquireOutcome::Timeout);
            }
            if code == DXGI_ERROR_ACCESS_LOST || code == DXGI_ERROR_INVALID_CALL {
                return Ok(DxgiAcquireOutcome::AccessLost);
            }
            return Err(MediaError::BackendUnavailable(format!(
                "DXGI AcquireNextFrame failed: {err}"
            ))
            .into());
        }

        // Strict RAII ReleaseFrame guard covering every path below.
        let _release_guard = AcquiredFrameGuard(self.dupl.clone());

        if include_cursor {
            self.pointer.update_from_frame(&self.dupl, &frame_info);
        }

        let mut desktop_bgra = if frame_info.LastPresentTime != 0
            || self.last_desktop_bgra.is_none()
        {
            let res = resource.ok_or_else(|| {
                MediaError::BackendUnavailable(
                    "DXGI AcquireNextFrame returned null resource".to_owned(),
                )
            })?;
            let src_tex: ID3D11Texture2D = res.cast().map_err(|e| {
                MediaError::BackendUnavailable(format!("DXGI resource is not ID3D11Texture2D: {e}"))
            })?;
            let Some((w, h, bgra)) = self.readback.copy_and_read_bgra(
                &self.device,
                &self.context,
                &src_tex,
                None,
                true,
            )?
            else {
                return Ok(DxgiAcquireOutcome::Timeout);
            };
            self.last_desktop_bgra = Some((w, h, bgra.clone()));
            (w, h, bgra)
        } else {
            self.last_desktop_bgra.clone().expect("checked is_some")
        };

        if include_cursor {
            self.pointer
                .composite_onto_bgra(desktop_bgra.0, desktop_bgra.1, &mut desktop_bgra.2);
        }

        Ok(DxgiAcquireOutcome::Frame {
            bgra: desktop_bgra.2,
            width: desktop_bgra.0,
            height: desktop_bgra.1,
        })
    }
}
