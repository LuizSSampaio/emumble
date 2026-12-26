//! Target-OS-gated `ffmpeg-sys-next` FFI helpers for hardware acceleration and low-level flags.
//!
//! All `unsafe` and `extern "C"` items for the codec subsystem live under `hw_ffi` so the
//! cross-platform codec modules remain strictly safe Rust.

mod decode_ctx;
mod vaapi_upload;

use std::ffi::{CString, c_void};
use std::path::Path;
use std::ptr;

use ffmpeg_next::ffi::{
    AV_CODEC_FLAG_GLOBAL_HEADER, AV_CODEC_FLAG_LOW_DELAY, AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX,
    AV_FRAME_FLAG_KEY, AV_LOG_ERROR, AV_OPT_SEARCH_CHILDREN, AVBufferRef, AVHWDeviceType,
    AVPixelFormat, AVRational, av_buffer_unref, av_hwdevice_ctx_create, av_log_set_level,
    av_opt_set, avcodec_get_hw_config,
};
use libc::c_int;

pub(crate) use decode_ctx::{HwDecodeCtx, SendSwsContext, transfer_hw_frame_to_sw};
pub(crate) use vaapi_upload::VaapiUploadCtx;

/// Hardware acceleration device family used by FFmpeg encoders and decoders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HwDeviceKind {
    NvencCuda,
    Vaapi,
    Qsv,
    D3d11va,
    Dxva2,
}

impl HwDeviceKind {
    pub(super) const fn av_device_type(self) -> AVHWDeviceType {
        match self {
            Self::NvencCuda => AVHWDeviceType::AV_HWDEVICE_TYPE_CUDA,
            Self::Vaapi => AVHWDeviceType::AV_HWDEVICE_TYPE_VAAPI,
            Self::Qsv => AVHWDeviceType::AV_HWDEVICE_TYPE_QSV,
            Self::D3d11va => AVHWDeviceType::AV_HWDEVICE_TYPE_D3D11VA,
            Self::Dxva2 => AVHWDeviceType::AV_HWDEVICE_TYPE_DXVA2,
        }
    }

    pub(super) const fn hw_pix_fmt(self) -> AVPixelFormat {
        match self {
            Self::NvencCuda => AVPixelFormat::AV_PIX_FMT_CUDA,
            Self::Vaapi => AVPixelFormat::AV_PIX_FMT_VAAPI,
            Self::Qsv => AVPixelFormat::AV_PIX_FMT_QSV,
            Self::D3d11va => AVPixelFormat::AV_PIX_FMT_D3D11,
            Self::Dxva2 => AVPixelFormat::AV_PIX_FMT_DXVA2_VLD,
        }
    }
}

/// Restricts FFmpeg internal log verbosity to errors and above.
pub(crate) fn set_log_level_error() {
    // SAFETY: `av_log_set_level` accepts any `c_int` log level constant and is safe to call once.
    unsafe {
        av_log_set_level(AV_LOG_ERROR);
    }
}

pub(super) fn try_create_hw_device(kind: HwDeviceKind) -> Option<*mut AVBufferRef> {
    let dev_type = kind.av_device_type();
    if let Some(ctx) = try_create_hw_device_with_path(dev_type, None) {
        return Some(ctx);
    }
    if kind == HwDeviceKind::Vaapi {
        for idx in 128..136 {
            let path = format!("/dev/dri/renderD{idx}");
            if Path::new(&path).exists()
                && let Some(ctx) = try_create_hw_device_with_path(dev_type, Some(&path))
            {
                return Some(ctx);
            }
        }
    }
    None
}

fn try_create_hw_device_with_path(
    dev_type: AVHWDeviceType,
    device: Option<&str>,
) -> Option<*mut AVBufferRef> {
    let c_dev = device.and_then(|s| CString::new(s).ok());
    let dev_ptr = c_dev.as_ref().map_or(ptr::null(), |s| s.as_ptr());
    let mut ctx: *mut AVBufferRef = ptr::null_mut();
    // SAFETY: `ctx` is an initialized stack out-pointer; `dev_ptr` is null or a valid CString.
    let ret = unsafe { av_hwdevice_ctx_create(&mut ctx, dev_type, dev_ptr, ptr::null_mut(), 0) };
    if ret >= 0 && !ctx.is_null() {
        Some(ctx)
    } else {
        if !ctx.is_null() {
            // SAFETY: `ctx` was allocated by `av_hwdevice_ctx_create` and must be unreferenced.
            unsafe { av_buffer_unref(&mut ctx) };
        }
        None
    }
}

/// Probes whether `av_hwdevice_ctx_create` succeeds for `kind` without panicking.
pub(crate) fn probe_hw_device(kind: HwDeviceKind) -> bool {
    let Some(mut ctx) = try_create_hw_device(kind) else {
        return false;
    };
    // SAFETY: `ctx` is a valid non-null `AVBufferRef` returned by `try_create_hw_device`.
    unsafe { av_buffer_unref(&mut ctx) };
    true
}

/// Returns `true` if `codec` advertises `AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX` for `kind`.
pub(crate) fn codec_supports_hw_device(codec: &ffmpeg_next::Codec, kind: HwDeviceKind) -> bool {
    let target = kind.av_device_type();
    for idx in 0..64 {
        // SAFETY: `codec.as_ptr()` is a valid static `AVCodec*` and `idx >= 0`.
        let cfg = unsafe { avcodec_get_hw_config(codec.as_ptr(), idx) };
        if cfg.is_null() {
            break;
        }
        // SAFETY: FFmpeg guarantees `cfg` points to a valid `AVCodecHWConfig` when non-null.
        let (methods, dev_type) = unsafe { ((*cfg).methods, (*cfg).device_type) };
        if dev_type == target && (methods & AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX as c_int) != 0 {
            return true;
        }
    }
    false
}

/// Marks `frame` as a keyframe using `AV_FRAME_FLAG_KEY` (compatible with FFmpeg 6.1 through 9.1).
pub(crate) fn set_frame_keyframe_flag(frame: &mut ffmpeg_next::frame::Video) {
    // SAFETY: `frame.as_mut_ptr()` returns a valid allocated `AVFrame*` owned by `frame`.
    unsafe {
        (*frame.as_mut_ptr()).flags |= AV_FRAME_FLAG_KEY as c_int;
    }
}

/// Sets a string option on `ctx` (searching child private data) via `av_opt_set`.
#[allow(dead_code)]
pub(crate) fn set_av_opt_str(ctx: &mut ffmpeg_next::codec::Context, key: &str, val: &str) -> bool {
    let (Ok(c_key), Ok(c_val)) = (CString::new(key), CString::new(val)) else {
        return false;
    };
    // SAFETY: `ctx.as_mut_ptr()` is a valid `AVCodecContext*` with `AVClass` as its first field.
    let ret = unsafe {
        av_opt_set(
            ctx.as_mut_ptr() as *mut c_void,
            c_key.as_ptr(),
            c_val.as_ptr(),
            AV_OPT_SEARCH_CHILDREN,
        )
    };
    ret >= 0
}

/// Configures rate control, time base, GOP, B-frame count, and flags on an encoder context.
pub(crate) fn configure_encoder_context(
    ctx: &mut ffmpeg_next::codec::Context,
    bitrate_bps: i64,
    fps: u32,
    max_b_frames: u32,
    gop: u32,
    low_delay: bool,
    global_header: bool,
) {
    let vbv_buf = (bitrate_bps / 2).clamp(32_000, i32::MAX as i64) as c_int;
    // SAFETY: `ctx.as_mut_ptr()` points to a valid un-opened `AVCodecContext` owned by `ctx`.
    unsafe {
        let avctx = ctx.as_mut_ptr();
        (*avctx).bit_rate = bitrate_bps;
        (*avctx).rc_min_rate = bitrate_bps;
        (*avctx).rc_max_rate = bitrate_bps;
        (*avctx).rc_buffer_size = vbv_buf;
        (*avctx).gop_size = gop as c_int;
        (*avctx).max_b_frames = max_b_frames as c_int;
        (*avctx).time_base = AVRational {
            num: 1,
            den: fps as c_int,
        };
        (*avctx).framerate = AVRational {
            num: fps as c_int,
            den: 1,
        };
        if low_delay {
            (*avctx).flags |= AV_CODEC_FLAG_LOW_DELAY as c_int;
        }
        if global_header {
            (*avctx).flags |= AV_CODEC_FLAG_GLOBAL_HEADER as c_int;
        }
    }
}
