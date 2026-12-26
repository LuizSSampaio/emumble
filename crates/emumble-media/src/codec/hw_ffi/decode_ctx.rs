//! Hardware decoder `AVHWDeviceContext`, `get_format` negotiation, and surface download.

use std::ffi::c_void;

use emumble_core::error::EmumbleError;
use ffmpeg_next::ffi::{
    AVBufferRef, AVCodecContext, AVPixelFormat, av_buffer_ref, av_buffer_unref,
    av_frame_copy_props, av_hwframe_transfer_data,
};
use ffmpeg_next::format::Pixel;
use ffmpeg_next::frame::Video;
use ffmpeg_next::software::scaling::{Context as SwsContext, Flags as SwsFlags};

use super::{HwDeviceKind, try_create_hw_device};
use crate::traits::MediaError;

/// `Send` wrapper around `ffmpeg_next::software::scaling::Context` for exclusive `Mutex` access.
pub(crate) struct SendSwsContext(SwsContext);

// SAFETY: `SwsContext` is owned exclusively by one `SwsScaler` inside a `Mutex` and is never
// accessed concurrently from multiple threads.
unsafe impl Send for SendSwsContext {}

impl SendSwsContext {
    pub(crate) fn get(
        src_fmt: Pixel,
        src_w: u32,
        src_h: u32,
        dst_fmt: Pixel,
        dst_w: u32,
        dst_h: u32,
    ) -> Result<Self, EmumbleError> {
        SwsContext::get(
            src_fmt,
            src_w,
            src_h,
            dst_fmt,
            dst_w,
            dst_h,
            SwsFlags::BILINEAR,
        )
        .map(Self)
        .map_err(|err| {
            MediaError::InvalidFrame(format!(
                "sws_getContext({src_fmt:?} {src_w}x{src_h} -> {dst_fmt:?} {dst_w}x{dst_h}) failed: {err}"
            ))
            .into()
        })
    }

    pub(crate) fn run(&mut self, input: &Video, output: &mut Video) -> Result<(), EmumbleError> {
        self.0
            .run(input, output)
            .map_err(|err| MediaError::InvalidFrame(format!("sws_scale failed: {err}")).into())
    }
}

/// Manages hardware decoder `AVHWDeviceContext` and `get_format` pixel-format negotiation.
pub(crate) struct HwDecodeCtx {
    device_ctx: *mut AVBufferRef,
    target_pix_fmt: AVPixelFormat,
}

// SAFETY: FFmpeg `AVBufferRef` is atomically reference-counted and `target_pix_fmt` is Copy.
unsafe impl Send for HwDecodeCtx {}
// SAFETY: `HwDecodeCtx` holds an immutable `AVBufferRef*` only cloned via `av_buffer_ref`.
unsafe impl Sync for HwDecodeCtx {}

impl HwDecodeCtx {
    /// Creates an `AVHWDeviceContext` for hardware decoding with `kind`.
    pub(crate) fn new(kind: HwDeviceKind) -> Result<Self, EmumbleError> {
        let device_ctx = try_create_hw_device(kind).ok_or_else(|| {
            MediaError::BackendUnavailable(format!("hw decode device {kind:?} unavailable"))
        })?;
        Ok(Self {
            device_ctx,
            target_pix_fmt: kind.hw_pix_fmt(),
        })
    }

    /// Attaches `hw_device_ctx` and installs `select_hw_pix_fmt` before opening the decoder.
    pub(crate) fn attach(&self, ctx: &mut ffmpeg_next::codec::Context) {
        // SAFETY: `ctx.as_mut_ptr()` and `self.device_ctx` are valid non-null pointers.
        unsafe {
            let avctx = ctx.as_mut_ptr();
            (*avctx).hw_device_ctx = av_buffer_ref(self.device_ctx);
            (*avctx).opaque = (self.target_pix_fmt as i32 as isize) as *mut c_void;
            (*avctx).get_format = Some(select_hw_pix_fmt);
        }
    }
}

impl Drop for HwDecodeCtx {
    fn drop(&mut self) {
        // SAFETY: `device_ctx` is an owned `AVBufferRef*` handle.
        unsafe {
            av_buffer_unref(&mut self.device_ctx);
        }
    }
}

/// FFmpeg `get_format` callback selecting the requested hardware `AVPixelFormat` when offered.
unsafe extern "C" fn select_hw_pix_fmt(
    ctx: *mut AVCodecContext,
    pix_fmts: *const AVPixelFormat,
) -> AVPixelFormat {
    if ctx.is_null() || pix_fmts.is_null() {
        return AVPixelFormat::AV_PIX_FMT_NONE;
    }
    // SAFETY: `ctx` was initialized with `opaque` encoding the target `AVPixelFormat` integer.
    let target = unsafe { (*ctx).opaque as isize as i32 };
    let mut fallback = AVPixelFormat::AV_PIX_FMT_NONE;
    let mut offset = 0usize;
    loop {
        // SAFETY: FFmpeg terminates the `pix_fmts` array with `AV_PIX_FMT_NONE`.
        let fmt = unsafe { *pix_fmts.add(offset) };
        if fmt == AVPixelFormat::AV_PIX_FMT_NONE {
            break;
        }
        if fmt as i32 == target {
            return fmt;
        }
        if fallback == AVPixelFormat::AV_PIX_FMT_NONE {
            fallback = fmt;
        }
        offset += 1;
    }
    fallback
}

/// Transfers a hardware-backed decoded `AVFrame` to CPU memory via `av_hwframe_transfer_data`.
pub(crate) fn transfer_hw_frame_to_sw(
    frame: &ffmpeg_next::frame::Video,
) -> Result<Option<ffmpeg_next::frame::Video>, EmumbleError> {
    // SAFETY: `frame.as_ptr()` is a valid decoded `AVFrame*`.
    let is_hw = unsafe { !(*frame.as_ptr()).hw_frames_ctx.is_null() };
    if !is_hw {
        return Ok(None);
    }
    let mut sw_frame = ffmpeg_next::frame::Video::empty();
    // SAFETY: `frame` holds a valid `hw_frames_ctx` surface and `sw_frame` is freshly allocated.
    let ret = unsafe { av_hwframe_transfer_data(sw_frame.as_mut_ptr(), frame.as_ptr(), 0) };
    if ret < 0 {
        return Err(MediaError::InvalidFrame(format!(
            "av_hwframe_transfer_data download failed ({ret})"
        ))
        .into());
    }
    // SAFETY: Both frames are valid allocated `AVFrame`s.
    unsafe {
        av_frame_copy_props(sw_frame.as_mut_ptr(), frame.as_ptr());
    }
    Ok(Some(sw_frame))
}
