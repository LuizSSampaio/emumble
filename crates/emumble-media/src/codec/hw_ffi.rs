//! Target-OS-gated `ffmpeg-next` FFI helpers for hardware acceleration and low-level flags.
//!
//! All `unsafe` and `extern "C"` items for the codec subsystem live in `hw_ffi` so the
//! cross-platform codec modules remain strictly safe Rust.

use std::ffi::{CString, c_int, c_void};
#[cfg(target_os = "linux")]
use std::path::Path;
use std::ptr;

use emumble_core::error::EmumbleError;
use ffmpeg_next::ffi::{
    AV_CODEC_FLAG_LOW_DELAY, AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX, AV_FRAME_FLAG_KEY,
    AV_LOG_ERROR, AVBufferRef, AVCodecContext, AVHWDeviceType, AVHWFramesContext, AVPixelFormat,
    AVRational, av_buffer_ref, av_buffer_unref, av_frame_copy_props, av_hwdevice_ctx_create,
    av_hwframe_ctx_alloc, av_hwframe_ctx_init, av_hwframe_get_buffer, av_hwframe_transfer_data,
    av_log_set_level, avcodec_get_hw_config,
};
use ffmpeg_next::format::Pixel;
use ffmpeg_next::frame::Video;
use ffmpeg_next::software::scaling::{Context as SwsContext, Flags as SwsFlags};

use crate::traits::MediaError;

/// RAII wrapper around an owned non-null FFmpeg `AVBufferRef*`.
struct AvBufferHandle(*mut AVBufferRef);

// SAFETY: FFmpeg `AVBufferRef` reference counting is atomic/thread-safe, and owners only share
// immutable references or clone via `av_buffer_ref`.
unsafe impl Send for AvBufferHandle {}
unsafe impl Sync for AvBufferHandle {}

impl AvBufferHandle {
    /// Wraps a freshly created `AVBufferRef*`, returning `None` if null.
    fn from_raw(ptr: *mut AVBufferRef) -> Option<Self> {
        (!ptr.is_null()).then_some(Self(ptr))
    }

    fn as_ptr(&self) -> *mut AVBufferRef {
        self.0
    }

    fn clone_ref(&self) -> *mut AVBufferRef {
        // SAFETY: `self.0` is a valid non-null `AVBufferRef*` kept alive by `self`.
        unsafe { av_buffer_ref(self.0) }
    }
}

impl Drop for AvBufferHandle {
    fn drop(&mut self) {
        // SAFETY: `self.0` is an owned non-null `AVBufferRef*`.
        unsafe {
            av_buffer_unref(&mut self.0);
        }
    }
}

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
    const fn av_device_type(self) -> AVHWDeviceType {
        match self {
            Self::NvencCuda => AVHWDeviceType::AV_HWDEVICE_TYPE_CUDA,
            Self::Vaapi => AVHWDeviceType::AV_HWDEVICE_TYPE_VAAPI,
            Self::Qsv => AVHWDeviceType::AV_HWDEVICE_TYPE_QSV,
            Self::D3d11va => AVHWDeviceType::AV_HWDEVICE_TYPE_D3D11VA,
            Self::Dxva2 => AVHWDeviceType::AV_HWDEVICE_TYPE_DXVA2,
        }
    }

    const fn hw_pix_fmt(self) -> AVPixelFormat {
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

fn try_create_hw_device(kind: HwDeviceKind) -> Option<AvBufferHandle> {
    let dev_type = kind.av_device_type();
    if let Some(ctx) = try_create_hw_device_with_path(dev_type, None) {
        return Some(ctx);
    }
    #[cfg(target_os = "linux")]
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
) -> Option<AvBufferHandle> {
    let c_dev = device.and_then(|s| CString::new(s).ok());
    let dev_ptr = c_dev.as_ref().map_or(ptr::null(), |s| s.as_ptr());
    let mut ctx: *mut AVBufferRef = ptr::null_mut();
    // SAFETY: `ctx` is an initialized stack out-pointer; `dev_ptr` is null or a valid CString.
    let ret = unsafe { av_hwdevice_ctx_create(&mut ctx, dev_type, dev_ptr, ptr::null_mut(), 0) };
    let handle = AvBufferHandle::from_raw(ctx);
    (ret >= 0).then_some(handle).flatten()
}

/// Probes whether `av_hwdevice_ctx_create` succeeds for `kind` without panicking.
pub(crate) fn probe_hw_device(kind: HwDeviceKind) -> bool {
    try_create_hw_device(kind).is_some()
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
pub(crate) fn set_frame_keyframe_flag(frame: &mut Video) {
    // SAFETY: `frame.as_mut_ptr()` returns a valid allocated `AVFrame*` owned by `frame`.
    unsafe {
        (*frame.as_mut_ptr()).flags |= AV_FRAME_FLAG_KEY as c_int;
    }
}

/// Configures rate control, time base, GOP, B-frame count, and flags on an encoder context.
pub(crate) fn configure_encoder_context(
    ctx: &mut ffmpeg_next::codec::Context,
    bitrate_bps: i64,
    fps: u32,
    max_b_frames: u32,
    gop: u32,
    low_delay: bool,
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
    }
}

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
    device_ctx: AvBufferHandle,
    target_pix_fmt: AVPixelFormat,
}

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
            (*avctx).hw_device_ctx = self.device_ctx.clone_ref();
            (*avctx).opaque = (self.target_pix_fmt as i32 as isize) as *mut c_void;
            (*avctx).get_format = Some(select_hw_pix_fmt);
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
pub(crate) fn transfer_hw_frame_to_sw(frame: &Video) -> Result<Option<Video>, EmumbleError> {
    // SAFETY: `frame.as_ptr()` is a valid decoded `AVFrame*`.
    let is_hw = unsafe { !(*frame.as_ptr()).hw_frames_ctx.is_null() };
    if !is_hw {
        return Ok(None);
    }
    let mut sw_frame = Video::empty();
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

/// Manages VAAPI `AVHWDeviceContext` + `AVHWFramesContext` for NV12->VAAPI frame uploads.
pub(crate) struct VaapiUploadCtx {
    device_ctx: AvBufferHandle,
    frames_ctx: AvBufferHandle,
}

impl VaapiUploadCtx {
    /// Allocates and initializes a VAAPI hardware frames pool of NV12 surfaces at `width x height`.
    pub(crate) fn new(width: u32, height: u32) -> Result<Self, EmumbleError> {
        let device_ctx = try_create_hw_device(HwDeviceKind::Vaapi).ok_or_else(|| {
            MediaError::EncoderUnavailable("vaapi hardware device unavailable".to_owned())
        })?;
        // SAFETY: `device_ctx` is a valid non-null `AVBufferRef` for `AV_HWDEVICE_TYPE_VAAPI`.
        let frames_raw = unsafe { av_hwframe_ctx_alloc(device_ctx.as_ptr()) };
        let frames_ctx = AvBufferHandle::from_raw(frames_raw).ok_or_else(|| {
            MediaError::EncoderUnavailable("av_hwframe_ctx_alloc failed for vaapi".to_owned())
        })?;
        // SAFETY: `(*frames_ctx).data` points to an `AVHWFramesContext` allocated above.
        unsafe {
            let hw_frames = (*frames_ctx.as_ptr()).data as *mut AVHWFramesContext;
            (*hw_frames).format = AVPixelFormat::AV_PIX_FMT_VAAPI;
            (*hw_frames).sw_format = AVPixelFormat::AV_PIX_FMT_NV12;
            (*hw_frames).width = width as c_int;
            (*hw_frames).height = height as c_int;
            (*hw_frames).initial_pool_size = 20;
        }
        // SAFETY: `frames_ctx` was populated with valid VAAPI/NV12 fields above.
        let init_ret = unsafe { av_hwframe_ctx_init(frames_ctx.as_ptr()) };
        if init_ret < 0 {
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
            (*avctx).hw_device_ctx = self.device_ctx.clone_ref();
            (*avctx).hw_frames_ctx = self.frames_ctx.clone_ref();
        }
    }

    /// Uploads a software NV12 `AVFrame` to a VAAPI hardware surface.
    pub(crate) fn upload(&self, sw_frame: &Video) -> Result<Video, EmumbleError> {
        let mut hw_frame = Video::empty();
        // SAFETY: `self.frames_ctx` is initialized and `hw_frame.as_mut_ptr()` is allocated.
        let buf_ret =
            unsafe { av_hwframe_get_buffer(self.frames_ctx.as_ptr(), hw_frame.as_mut_ptr(), 0) };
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
