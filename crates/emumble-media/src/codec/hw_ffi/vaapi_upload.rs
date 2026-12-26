//! VAAPI `AVHWDeviceContext` + `AVHWFramesContext` NV12 upload helper.

use std::ffi::c_int;

use emumble_core::error::EmumbleError;
use ffmpeg_next::ffi::{
    AVBufferRef, AVHWFramesContext, AVPixelFormat, av_buffer_ref, av_buffer_unref,
    av_frame_copy_props, av_hwframe_ctx_alloc, av_hwframe_ctx_init, av_hwframe_get_buffer,
    av_hwframe_transfer_data,
};

use super::{HwDeviceKind, try_create_hw_device};
use crate::traits::MediaError;

/// Manages VAAPI `AVHWDeviceContext` + `AVHWFramesContext` for NV12->VAAPI frame uploads.
pub(crate) struct VaapiUploadCtx {
    device_ctx: *mut AVBufferRef,
    frames_ctx: *mut AVBufferRef,
}

// SAFETY: FFmpeg `AVBufferRef` reference counting is thread-safe and `VaapiUploadCtx` is only
// accessed behind `&mut FfmpegVideoEncoder`.
unsafe impl Send for VaapiUploadCtx {}
// SAFETY: `VaapiUploadCtx` exposes no interior mutability across shared references.
unsafe impl Sync for VaapiUploadCtx {}

impl VaapiUploadCtx {
    /// Allocates and initializes a VAAPI hardware frames pool of NV12 surfaces at `width x height`.
    pub(crate) fn new(width: u32, height: u32) -> Result<Self, EmumbleError> {
        let mut device_ctx = try_create_hw_device(HwDeviceKind::Vaapi).ok_or_else(|| {
            MediaError::EncoderUnavailable("vaapi hardware device unavailable".to_owned())
        })?;
        // SAFETY: `device_ctx` is a valid non-null `AVBufferRef` for `AV_HWDEVICE_TYPE_VAAPI`.
        let mut frames_ctx = unsafe { av_hwframe_ctx_alloc(device_ctx) };
        if frames_ctx.is_null() {
            // SAFETY: `device_ctx` must be released on allocation failure.
            unsafe { av_buffer_unref(&mut device_ctx) };
            return Err(MediaError::EncoderUnavailable(
                "av_hwframe_ctx_alloc failed for vaapi".to_owned(),
            )
            .into());
        }
        // SAFETY: `(*frames_ctx).data` points to an `AVHWFramesContext` allocated above.
        unsafe {
            let hw_frames = (*frames_ctx).data as *mut AVHWFramesContext;
            (*hw_frames).format = AVPixelFormat::AV_PIX_FMT_VAAPI;
            (*hw_frames).sw_format = AVPixelFormat::AV_PIX_FMT_NV12;
            (*hw_frames).width = width as c_int;
            (*hw_frames).height = height as c_int;
            (*hw_frames).initial_pool_size = 20;
        }
        // SAFETY: `frames_ctx` was populated with valid VAAPI/NV12 fields above.
        let init_ret = unsafe { av_hwframe_ctx_init(frames_ctx) };
        if init_ret < 0 {
            // SAFETY: Release both buffer refs on initialization error.
            unsafe {
                av_buffer_unref(&mut frames_ctx);
                av_buffer_unref(&mut device_ctx);
            }
            return Err(MediaError::EncoderUnavailable(format!(
                "av_hwframe_ctx_init failed for vaapi ({init_ret})"
            ))
            .into());
        }
        Ok(Self {
            device_ctx,
            frames_ctx,
        })
    }

    /// Attaches `hw_device_ctx` and `hw_frames_ctx` to an un-opened encoder context.
    pub(crate) fn attach(&self, ctx: &mut ffmpeg_next::codec::Context) {
        // SAFETY: `ctx.as_mut_ptr()`, `device_ctx`, and `frames_ctx` are valid non-null pointers.
        unsafe {
            let avctx = ctx.as_mut_ptr();
            (*avctx).hw_device_ctx = av_buffer_ref(self.device_ctx);
            (*avctx).hw_frames_ctx = av_buffer_ref(self.frames_ctx);
        }
    }

    /// Uploads a software NV12 `AVFrame` to a VAAPI hardware surface.
    pub(crate) fn upload(
        &self,
        sw_frame: &ffmpeg_next::frame::Video,
    ) -> Result<ffmpeg_next::frame::Video, EmumbleError> {
        let mut hw_frame = ffmpeg_next::frame::Video::empty();
        // SAFETY: `self.frames_ctx` is initialized and `hw_frame.as_mut_ptr()` is allocated.
        let buf_ret = unsafe { av_hwframe_get_buffer(self.frames_ctx, hw_frame.as_mut_ptr(), 0) };
        if buf_ret < 0 {
            return Err(MediaError::InvalidFrame(format!(
                "av_hwframe_get_buffer failed ({buf_ret})"
            ))
            .into());
        }
        // SAFETY: Both `hw_frame` and `sw_frame` have matching NV12 dimensions and valid buffers.
        let xfer_ret =
            unsafe { av_hwframe_transfer_data(hw_frame.as_mut_ptr(), sw_frame.as_ptr(), 0) };
        if xfer_ret < 0 {
            return Err(MediaError::InvalidFrame(format!(
                "av_hwframe_transfer_data upload failed ({xfer_ret})"
            ))
            .into());
        }
        // SAFETY: Both frames are valid allocated `AVFrame`s.
        unsafe {
            av_frame_copy_props(hw_frame.as_mut_ptr(), sw_frame.as_ptr());
        }
        Ok(hw_frame)
    }
}

impl Drop for VaapiUploadCtx {
    fn drop(&mut self) {
        // SAFETY: `frames_ctx` and `device_ctx` are owned `AVBufferRef*` handles.
        unsafe {
            av_buffer_unref(&mut self.frames_ctx);
            av_buffer_unref(&mut self.device_ctx);
        }
    }
}
