//! Shared Windows COM/WinRT apartment RAII guards and D3D11 staging CPU readback helper.

use emumble_core::error::EmumbleError;
use windows::Win32::Foundation::RPC_E_CHANGED_MODE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_STAGING, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};

use crate::traits::MediaError;

/// RAII guard for COM multithreaded apartment initialization on worker threads.
pub(super) struct ComMtaGuard {
    should_uninit: bool,
}

impl ComMtaGuard {
    /// Initializes COM MTA, treating `RPC_E_CHANGED_MODE` as already-initialized non-fatal.
    pub(super) fn init_mta() -> Result<Self, EmumbleError> {
        // SAFETY: initializes COM apartment on the calling thread.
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

impl Drop for ComMtaGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            // SAFETY: pairs with successful `CoInitializeEx` on the same thread.
            unsafe {
                CoUninitialize();
            }
        }
    }
}

/// RAII guard for WinRT multithreaded apartment initialization on worker threads.
pub(super) struct WinRtApartmentGuard {
    should_uninit: bool,
}

impl WinRtApartmentGuard {
    /// Initializes WinRT MTA, treating `RPC_E_CHANGED_MODE` as already-initialized non-fatal.
    pub(super) fn init_mta() -> Result<Self, EmumbleError> {
        // SAFETY: initializes WinRT MTA on the worker thread.
        match unsafe { RoInitialize(RO_INIT_MULTITHREADED) } {
            Ok(()) => Ok(Self {
                should_uninit: true,
            }),
            Err(err) if err.code() == RPC_E_CHANGED_MODE => Ok(Self {
                should_uninit: false,
            }),
            Err(err) => {
                Err(MediaError::BackendUnavailable(format!("RoInitialize failed: {err}")).into())
            }
        }
    }
}

impl Drop for WinRtApartmentGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            // SAFETY: pairs with successful `RoInitialize` on the same thread.
            unsafe {
                RoUninitialize();
            }
        }
    }
}

struct MappedTextureGuard<'a> {
    context: &'a ID3D11DeviceContext,
    texture: &'a ID3D11Texture2D,
}

impl Drop for MappedTextureGuard<'_> {
    fn drop(&mut self) {
        // SAFETY: pairs with `ID3D11DeviceContext::Map`.
        unsafe {
            self.context.Unmap(self.texture, 0);
        }
    }
}

/// Reusable CPU-readable D3D11 staging texture for GPU-to-CPU `BGRA8` readback.
#[derive(Default)]
pub(super) struct D3d11StagingReadback {
    staging: Option<ID3D11Texture2D>,
    staging_size: (u32, u32),
}

impl D3d11StagingReadback {
    pub(super) fn reset(&mut self) {
        self.staging = None;
        self.staging_size = (0, 0);
    }

    /// Copies `src_tex` into a reusable staging texture and returns tightly packed `BGRA8` bytes.
    pub(super) fn copy_and_read_bgra(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        src_tex: &ID3D11Texture2D,
        max_dims: Option<(u32, u32)>,
        force_opaque: bool,
    ) -> Result<Option<(u32, u32, Vec<u8>)>, EmumbleError> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: `desc` is a valid out pointer.
        unsafe { src_tex.GetDesc(&mut desc) };
        let (width, height) = match max_dims {
            Some((mw, mh)) => (mw.min(desc.Width), mh.min(desc.Height)),
            None => (desc.Width, desc.Height),
        };
        if width == 0 || height == 0 {
            return Ok(None);
        }

        let staging = self.ensure_staging(device, &desc)?;
        // SAFETY: staging texture matches dimensions and format of `src_tex`.
        unsafe { context.CopyResource(&staging, src_tex) };

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: maps CPU staging texture for reading.
        unsafe { context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped)) }
            .map_err(|e| MediaError::BackendUnavailable(format!("D3D11 Map failed: {e}")))?;

        let _unmap_guard = MappedTextureGuard {
            context,
            texture: &staging,
        };
        let bgra = copy_mapped_bgra(&mapped, width, height, force_opaque)?;
        Ok(Some((width, height, bgra)))
    }

    fn ensure_staging(
        &mut self,
        device: &ID3D11Device,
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
            // SAFETY: creates a CPU-readable staging texture on `device`.
            unsafe { device.CreateTexture2D(&staging_desc, None, Some(&mut tex)) }.map_err(
                |e| MediaError::BackendUnavailable(format!("CreateTexture2D failed: {e}")),
            )?;
            self.staging = tex;
            self.staging_size = dims;
        }
        self.staging.clone().ok_or_else(|| {
            MediaError::BackendUnavailable("D3D11 staging texture missing".to_owned()).into()
        })
    }
}

fn copy_mapped_bgra(
    mapped: &D3D11_MAPPED_SUBRESOURCE,
    width: u32,
    height: u32,
    force_opaque: bool,
) -> Result<Vec<u8>, EmumbleError> {
    let row_bytes = (width as usize) * 4;
    let pitch = mapped.RowPitch as usize;
    if mapped.pData.is_null() || pitch < row_bytes {
        return Err(MediaError::InvalidFrame("invalid D3D11 mapped row pitch".to_owned()).into());
    }
    let mut out = vec![0u8; row_bytes * (height as usize)];
    let base = mapped.pData.cast::<u8>();
    for y in 0..height as usize {
        // SAFETY: `base` points to `height` rows of `pitch >= row_bytes` bytes while mapped.
        let src_row = unsafe { std::slice::from_raw_parts(base.add(y * pitch), row_bytes) };
        let dst_row = &mut out[y * row_bytes..(y + 1) * row_bytes];
        dst_row.copy_from_slice(src_row);
        if force_opaque {
            for px in dst_row.as_chunks_mut::<4>().0 {
                px[3] = 0xFF;
            }
        }
    }
    Ok(out)
}
