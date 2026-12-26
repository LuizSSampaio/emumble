//! COM MTA guard, DXGI adapter/output enumeration, D3D11 device setup, and CPU copy.

use emumble_core::error::EmumbleError;

#[cfg(target_os = "windows")]
use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION,
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext,
};
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1, IDXGIOutput1, IDXGIOutputDuplication,
};
#[cfg(target_os = "windows")]
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
#[cfg(target_os = "windows")]
use windows::core::Interface;

use crate::traits::{CaptureSourceInfo, CaptureSourceKind, MediaError};

const DXGI_MONITOR_PREFIX: &str = "dxgi-monitor:";

/// RAII guard for COM multithreaded apartment initialization on worker threads.
pub struct ComApartmentGuard {
    should_uninit: bool,
}

impl ComApartmentGuard {
    /// Initializes COM MTA, treating `RPC_E_CHANGED_MODE` as already-initialized non-fatal.
    #[cfg(target_os = "windows")]
    pub fn init_mta() -> Result<Self, EmumbleError> {
        // SAFETY: initializing COM apartment on the calling thread.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr.is_ok() {
            Ok(Self {
                should_uninit: true,
            })
        } else if hr == RPC_E_CHANGED_MODE {
            Ok(Self {
                should_uninit: false,
            })
        } else {
            Err(MediaError::BackendUnavailable(format!("CoInitializeEx failed: {hr:?}")).into())
        }
    }
}

#[cfg(target_os = "windows")]
impl Drop for ComApartmentGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            // SAFETY: pairs with successful `CoInitializeEx` on the same thread.
            unsafe {
                CoUninitialize();
            }
        }
    }
}

/// Parses `dxgi-monitor:<adapter>:<output>` source identifiers.
pub fn parse_dxgi_source_id(source_id: &str) -> Result<(u32, u32), EmumbleError> {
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

/// Enumerates attached desktop monitors via DXGI adapters/outputs.
#[cfg(target_os = "windows")]
pub fn enumerate_dxgi_monitors() -> Result<Vec<CaptureSourceInfo>, EmumbleError> {
    let _com = ComApartmentGuard::init_mta()?;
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

#[cfg(target_os = "windows")]
pub(super) fn create_duplication(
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

#[cfg(target_os = "windows")]
pub(super) fn copy_mapped_bgra(
    mapped: &D3D11_MAPPED_SUBRESOURCE,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, EmumbleError> {
    let row_bytes = (width as usize) * 4;
    let pitch = mapped.RowPitch as usize;
    if mapped.pData.is_null() || pitch < row_bytes {
        return Err(MediaError::InvalidFrame("invalid DXGI mapped row pitch".to_owned()).into());
    }
    let mut out = vec![0u8; row_bytes * (height as usize)];
    let base = mapped.pData.cast::<u8>();
    for y in 0..height as usize {
        // SAFETY: `base` points to `height` rows of `pitch >= row_bytes` bytes while mapped.
        let src_row = unsafe { std::slice::from_raw_parts(base.add(y * pitch), row_bytes) };
        out[y * row_bytes..(y + 1) * row_bytes].copy_from_slice(src_row);
        for px in out[y * row_bytes..(y + 1) * row_bytes]
            .as_chunks_mut::<4>()
            .0
        {
            px[3] = 0xFF;
        }
    }
    Ok(out)
}
