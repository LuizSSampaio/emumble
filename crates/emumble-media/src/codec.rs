//! FFmpeg video encode/decode pipeline with hardware acceleration and software fallback.

mod annexb;
mod decoder;
mod encoder;
mod encoder_open;
#[cfg(any(target_os = "linux", target_os = "windows"))]
pub(crate) mod hw_ffi;
mod probe;
mod sws;

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
mod hw_ffi {
    use emumble_core::error::EmumbleError;

    use crate::traits::MediaError;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub(crate) enum HwDeviceKind {
        NvencCuda,
        Vaapi,
        Qsv,
        D3d11va,
        Dxva2,
    }

    pub(crate) fn set_log_level_error() {}
    pub(crate) fn probe_hw_device(_kind: HwDeviceKind) -> bool {
        false
    }
    pub(crate) fn codec_supports_hw_device(
        _codec: &ffmpeg_next::Codec,
        _kind: HwDeviceKind,
    ) -> bool {
        false
    }
    pub(crate) fn set_frame_keyframe_flag(_frame: &mut ffmpeg_next::frame::Video) {}
    pub(crate) fn configure_encoder_context(
        _ctx: &mut ffmpeg_next::codec::Context,
        _bitrate_bps: i64,
        _fps: u32,
        _max_b_frames: u32,
        _gop: u32,
        _low_delay: bool,
        _global_header: bool,
    ) {
    }
    pub(crate) struct VaapiUploadCtx;
    impl VaapiUploadCtx {
        pub(crate) fn new(_width: u32, _height: u32) -> Result<Self, EmumbleError> {
            Err(MediaError::EncoderUnavailable("vaapi unsupported on this os".to_owned()).into())
        }
        pub(crate) fn attach(&self, _ctx: &mut ffmpeg_next::codec::Context) {}
        pub(crate) fn upload(
            &self,
            _sw_frame: &ffmpeg_next::frame::Video,
        ) -> Result<ffmpeg_next::frame::Video, EmumbleError> {
            Err(MediaError::EncoderUnavailable("vaapi unsupported on this os".to_owned()).into())
        }
    }
    pub(crate) struct HwDecodeCtx;
    impl HwDecodeCtx {
        pub(crate) fn new(_kind: HwDeviceKind) -> Result<Self, EmumbleError> {
            Err(
                MediaError::BackendUnavailable("hw decode unsupported on this os".to_owned())
                    .into(),
            )
        }
        pub(crate) fn attach(&self, _ctx: &mut ffmpeg_next::codec::Context) {}
    }
    pub(crate) fn transfer_hw_frame_to_sw(
        _frame: &ffmpeg_next::frame::Video,
    ) -> Result<Option<ffmpeg_next::frame::Video>, EmumbleError> {
        Ok(None)
    }
    pub(crate) struct SendSwsContext {
        src_fmt: ffmpeg_next::format::Pixel,
        src_w: u32,
        src_h: u32,
        dst_fmt: ffmpeg_next::format::Pixel,
        dst_w: u32,
        dst_h: u32,
    }
    impl SendSwsContext {
        pub(crate) fn get(
            src_fmt: ffmpeg_next::format::Pixel,
            src_w: u32,
            src_h: u32,
            dst_fmt: ffmpeg_next::format::Pixel,
            dst_w: u32,
            dst_h: u32,
        ) -> Result<Self, EmumbleError> {
            Ok(Self {
                src_fmt,
                src_w,
                src_h,
                dst_fmt,
                dst_w,
                dst_h,
            })
        }
        pub(crate) fn run(
            &mut self,
            input: &ffmpeg_next::frame::Video,
            output: &mut ffmpeg_next::frame::Video,
        ) -> Result<(), EmumbleError> {
            let mut ctx = ffmpeg_next::software::scaling::Context::get(
                self.src_fmt,
                self.src_w,
                self.src_h,
                self.dst_fmt,
                self.dst_w,
                self.dst_h,
                ffmpeg_next::software::scaling::Flags::BILINEAR,
            )
            .map_err(|err| MediaError::InvalidFrame(format!("sws_getContext failed: {err}")))?;
            ctx.run(input, output)
                .map_err(|err| MediaError::InvalidFrame(format!("sws_scale failed: {err}")).into())
        }
    }
}

pub use decoder::FfmpegVideoDecoder;
pub use encoder::FfmpegVideoEncoder;
pub use probe::{init_ffmpeg, probe_decoder_capabilities, probe_encoder_capabilities};
