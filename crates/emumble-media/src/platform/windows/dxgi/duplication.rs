//! DXGI Desktop Duplication session, strict RAII frame release, and CPU staging.

use emumble_core::error::EmumbleError;

#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_STAGING, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
#[cfg(target_os = "windows")]
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_INVALID_CALL, DXGI_ERROR_WAIT_TIMEOUT,
    DXGI_OUTDUPL_FRAME_INFO, IDXGIOutputDuplication, IDXGIResource,
};
#[cfg(target_os = "windows")]
use windows::core::Interface;

use super::cursor::DxgiPointerState;
use super::device::{copy_mapped_bgra, create_duplication};
use crate::traits::MediaError;

/// Outcome of acquiring a frame from `IDXGIOutputDuplication`.
pub enum DxgiAcquireOutcome {
    Frame {
        bgra: Vec<u8>,
        width: u32,
        height: u32,
    },
    Timeout,
    AccessLost,
}

#[cfg(target_os = "windows")]
struct AcquiredFrameGuard(IDXGIOutputDuplication);

#[cfg(target_os = "windows")]
impl Drop for AcquiredFrameGuard {
    fn drop(&mut self) {
        // SAFETY: always pairs with a successful `AcquireNextFrame`.
        unsafe {
            let _ = self.0.ReleaseFrame();
        }
    }
}

#[cfg(target_os = "windows")]
struct MappedTextureGuard<'a> {
    context: &'a ID3D11DeviceContext,
    texture: &'a ID3D11Texture2D,
}

#[cfg(target_os = "windows")]
impl Drop for MappedTextureGuard<'_> {
    fn drop(&mut self) {
        // SAFETY: pairs with `ID3D11DeviceContext::Map`.
        unsafe {
            self.context.Unmap(self.texture, 0);
        }
    }
}

/// Active DXGI Desktop Duplication state with CPU staging readback and pointer state.
#[cfg(target_os = "windows")]
pub struct DxgiDuplicator {
    adapter_idx: u32,
    output_idx: u32,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    dupl: IDXGIOutputDuplication,
    staging: Option<ID3D11Texture2D>,
    staging_size: (u32, u32),
    last_desktop_bgra: Option<(u32, u32, Vec<u8>)>,
    pointer: DxgiPointerState,
}

#[cfg(target_os = "windows")]
impl DxgiDuplicator {
    /// Creates a new DXGI duplicator for `(adapter_idx, output_idx)`.
    pub fn open(adapter_idx: u32, output_idx: u32) -> Result<Self, EmumbleError> {
        let (device, context, dupl) = create_duplication(adapter_idx, output_idx)?;
        Ok(Self {
            adapter_idx,
            output_idx,
            device,
            context,
            dupl,
            staging: None,
            staging_size: (0, 0),
            last_desktop_bgra: None,
            pointer: DxgiPointerState::default(),
        })
    }

    /// Rebuilds the D3D11 device and `IDXGIOutputDuplication` after `DXGI_ERROR_ACCESS_LOST`.
    pub fn recreate(&mut self) -> Result<(), EmumbleError> {
        self.staging = None;
        self.staging_size = (0, 0);
        let (device, context, dupl) = create_duplication(self.adapter_idx, self.output_idx)?;
        self.device = device;
        self.context = context;
        self.dupl = dupl;
        Ok(())
    }

    /// Acquires and reads back the next desktop frame, compositing the cursor if requested.
    pub fn acquire_frame(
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
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            // SAFETY: `desc` is a valid out pointer.
            unsafe { src_tex.GetDesc(&mut desc) };
            let (w, h) = (desc.Width, desc.Height);
            if w == 0 || h == 0 {
                return Ok(DxgiAcquireOutcome::Timeout);
            }
            let staging = self.ensure_staging(&desc)?;
            // SAFETY: staging texture matches dimensions and format of `src_tex`.
            unsafe { self.context.CopyResource(&staging, &src_tex) };

            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            // SAFETY: maps CPU staging texture for reading.
            unsafe {
                self.context
                    .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
            }
            .map_err(|e| MediaError::BackendUnavailable(format!("D3D11 Map failed: {e}")))?;
            let bgra = {
                let _unmap_guard = MappedTextureGuard {
                    context: &self.context,
                    texture: &staging,
                };
                copy_mapped_bgra(&mapped, w, h)?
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
            // SAFETY: creates a CPU-readable staging texture on `self.device`.
            unsafe {
                self.device
                    .CreateTexture2D(&staging_desc, None, Some(&mut tex))
            }
            .map_err(|e| MediaError::BackendUnavailable(format!("CreateTexture2D failed: {e}")))?;
            self.staging = tex;
            self.staging_size = dims;
        }
        self.staging.clone().ok_or_else(|| {
            MediaError::BackendUnavailable("DXGI staging texture missing".to_owned()).into()
        })
    }
}
