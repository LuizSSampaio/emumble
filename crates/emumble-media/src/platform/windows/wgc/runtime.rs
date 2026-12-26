//! `Direct3D11CaptureFramePool` and `GraphicsCaptureSession` runtime for WGC.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use emumble_core::error::EmumbleError;

#[cfg(target_os = "windows")]
use windows::Foundation::TypedEventHandler;
#[cfg(target_os = "windows")]
use windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
#[cfg(target_os = "windows")]
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
#[cfg(target_os = "windows")]
use windows::Graphics::DirectX::DirectXPixelFormat;
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
    D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING,
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
#[cfg(target_os = "windows")]
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
#[cfg(target_os = "windows")]
use windows::core::{IInspectable, Interface};

use super::apartment::{SignalPair, copy_wgc_mapped_bgra};
use super::enum_windows::WgcTarget;
use crate::platform::windows::WgcConfig;
use crate::traits::MediaError;

#[cfg(target_os = "windows")]
pub(super) struct WgcCaptureRuntime {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    winrt_device: IDirect3DDevice,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    item: GraphicsCaptureItem,
    pub(super) pool_size: windows::Graphics::SizeInt32,
    staging: Option<ID3D11Texture2D>,
    staging_size: (u32, u32),
    pub(super) signal: Arc<SignalPair>,
    pub(super) item_closed: Arc<AtomicBool>,
    frame_token: i64,
    closed_token: i64,
}

#[cfg(target_os = "windows")]
impl WgcCaptureRuntime {
    pub(super) fn open(
        target: WgcTarget,
        cfg: WgcConfig,
        include_cursor: bool,
    ) -> Result<Self, EmumbleError> {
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
            staging: None,
            staging_size: (0, 0),
            signal,
            item_closed,
            frame_token,
            closed_token,
        })
    }

    pub(super) fn try_read_frame(&mut self) -> Result<Option<(u32, u32, Vec<u8>)>, EmumbleError> {
        let Ok(frame) = self.pool.TryGetNextFrame() else {
            return Ok(None);
        };
        let content_size = frame
            .ContentSize()
            .map_err(|e| MediaError::BackendUnavailable(format!("WGC ContentSize failed: {e}")))?;
        if content_size.Width <= 0 || content_size.Height <= 0 {
            let _ = frame.Close();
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
            .Surface()
            .map_err(|e| MediaError::BackendUnavailable(format!("WGC Surface failed: {e}")))?;
        let access: IDirect3DDxgiInterfaceAccess = surface.cast().map_err(|e| {
            MediaError::BackendUnavailable(format!("WGC DxgiInterfaceAccess cast failed: {e}"))
        })?;
        // SAFETY: retrieves underlying ID3D11Texture2D from the WGC Direct3DSurface.
        let src_tex: ID3D11Texture2D = unsafe { access.GetInterface() }.map_err(|e| {
            MediaError::BackendUnavailable(format!("WGC GetInterface<ID3D11Texture2D> failed: {e}"))
        })?;

        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: `desc` is a valid out pointer.
        unsafe { src_tex.GetDesc(&mut desc) };
        let w = (content_size.Width as u32).min(desc.Width);
        let h = (content_size.Height as u32).min(desc.Height);
        if w == 0 || h == 0 {
            let _ = frame.Close();
            return Ok(None);
        }

        let staging = self.ensure_staging(&desc)?;
        // SAFETY: copies GPU surface into CPU staging texture.
        unsafe { self.context.CopyResource(&staging, &src_tex) };

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: maps staging texture for CPU readback.
        unsafe {
            self.context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
        }
        .map_err(|e| MediaError::BackendUnavailable(format!("WGC D3D11 Map failed: {e}")))?;
        let bgra = copy_wgc_mapped_bgra(&mapped, w, h);
        // SAFETY: pairs with `Map` above.
        unsafe { self.context.Unmap(&staging, 0) };
        let _ = frame.Close();
        bgra.map(|bytes| Some((w, h, bytes)))
    }

    fn ensure_staging(
        &mut self,
        src_desc: &D3D11_TEXTURE2D_DESC,
    ) -> Result<ID3D11Texture2D, EmumbleError> {
        let dims = (src_desc.Width, src_desc.Height);
        if self.staging.is_none() || self.staging_size != dims {
            let mut staging_desc = *src_desc;
            staging_desc.Usage = D3D11_USAGE_STAGING;
            staging_desc.BindFlags = 0;
            staging_desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            staging_desc.MiscFlags = 0;
            staging_desc.MipLevels = 1;
            staging_desc.ArraySize = 1;
            let mut tex: Option<ID3D11Texture2D> = None;
            // SAFETY: creates staging texture on `self.device`.
            unsafe {
                self.device
                    .CreateTexture2D(&staging_desc, None, Some(&mut tex))
            }
            .map_err(|e| {
                MediaError::BackendUnavailable(format!("WGC CreateTexture2D failed: {e}"))
            })?;
            self.staging = tex;
            self.staging_size = dims;
        }
        self.staging.clone().ok_or_else(|| {
            MediaError::BackendUnavailable("WGC staging texture missing".to_owned()).into()
        })
    }
}

#[cfg(target_os = "windows")]
impl Drop for WgcCaptureRuntime {
    fn drop(&mut self) {
        let _ = self.pool.RemoveFrameArrived(self.frame_token);
        let _ = self.item.RemoveClosed(self.closed_token);
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}
