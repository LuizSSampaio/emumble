//! Cached FFmpeg `swscale` pixel-format conversion and tightly packed frame helpers.

use std::sync::Arc;

use emumble_core::error::EmumbleError;
use ffmpeg_next::format::Pixel;
use ffmpeg_next::frame::Video;

use super::hw_ffi::SendSwsContext;
use crate::traits::{CapturedVideoFrame, DecodedVideoFrame, MediaError, PixelFormat};

/// Cached `swscale` converter reused across frames while dimensions and formats stay constant.
pub(crate) struct SwsScaler {
    ctx: Option<SendSwsContext>,
    key: Option<(Pixel, u32, u32, Pixel, u32, u32)>,
}

impl Default for SwsScaler {
    fn default() -> Self {
        Self::new()
    }
}

impl SwsScaler {
    pub(crate) fn new() -> Self {
        Self {
            ctx: None,
            key: None,
        }
    }

    /// Invalidates the cached `SwsContext` (for example on mid-stream encoder resize).
    pub(crate) fn reset(&mut self) {
        self.ctx = None;
        self.key = None;
    }

    /// Converts a captured `BGRA8`/`RGBA8`/`NV12` frame into an `AVFrame` at `(dst_fmt, dst_w, dst_h)`.
    pub(crate) fn captured_to_av_frame(
        &mut self,
        frame: &CapturedVideoFrame,
        dst_fmt: Pixel,
        dst_w: u32,
        dst_h: u32,
    ) -> Result<Video, EmumbleError> {
        let src_frame = copy_captured_to_av_frame(frame)?;
        let src_fmt = src_frame.format();
        let src_w = src_frame.width();
        let src_h = src_frame.height();

        if src_fmt == dst_fmt && src_w == dst_w && src_h == dst_h {
            return Ok(src_frame);
        }

        let ctx = self.ensure_context(src_fmt, src_w, src_h, dst_fmt, dst_w, dst_h)?;
        let mut dst_frame = Video::new(dst_fmt, dst_w, dst_h);
        ctx.run(&src_frame, &mut dst_frame)?;
        Ok(dst_frame)
    }

    /// Converts any decoded software `AVFrame` into a tightly packed `RGBA8` [`DecodedVideoFrame`].
    pub(crate) fn decoded_to_rgba8(
        &mut self,
        frame: &Video,
        pts_us: u64,
    ) -> Result<DecodedVideoFrame, EmumbleError> {
        let w = frame.width();
        let h = frame.height();
        let src_fmt = frame.format();
        if w == 0 || h == 0 || src_fmt == Pixel::None {
            return Err(MediaError::InvalidFrame(format!(
                "decoded frame has invalid geometry {w}x{h} ({src_fmt:?})"
            ))
            .into());
        }

        if src_fmt == Pixel::RGBA {
            let rgba = pack_rgba_tight(frame, w, h)?;
            return DecodedVideoFrame::new(w, h, Arc::from(rgba), pts_us).map_err(Into::into);
        }

        let ctx = self.ensure_context(src_fmt, w, h, Pixel::RGBA, w, h)?;
        let mut rgba_frame = Video::new(Pixel::RGBA, w, h);
        ctx.run(frame, &mut rgba_frame)?;
        let rgba = pack_rgba_tight(&rgba_frame, w, h)?;
        DecodedVideoFrame::new(w, h, Arc::from(rgba), pts_us).map_err(Into::into)
    }

    fn ensure_context(
        &mut self,
        src_fmt: Pixel,
        src_w: u32,
        src_h: u32,
        dst_fmt: Pixel,
        dst_w: u32,
        dst_h: u32,
    ) -> Result<&mut SendSwsContext, EmumbleError> {
        let next_key = (src_fmt, src_w, src_h, dst_fmt, dst_w, dst_h);
        if self.key != Some(next_key) || self.ctx.is_none() {
            let ctx = SendSwsContext::get(src_fmt, src_w, src_h, dst_fmt, dst_w, dst_h)?;
            self.ctx = Some(ctx);
            self.key = Some(next_key);
        }
        Ok(self.ctx.as_mut().expect("swscale context populated above"))
    }
}

fn copy_captured_to_av_frame(frame: &CapturedVideoFrame) -> Result<Video, EmumbleError> {
    frame.meta.validate()?;
    let required = frame.meta.required_buffer_bytes()?;
    if frame.data.len() < required {
        return Err(MediaError::InvalidFrame(format!(
            "captured frame len {} < required {required}",
            frame.data.len()
        ))
        .into());
    }

    let w = frame.meta.width;
    let h = frame.meta.height;
    let src_stride = frame.meta.stride as usize;

    match frame.meta.format {
        PixelFormat::Bgra8 | PixelFormat::Rgba8 => {
            let av_fmt = match frame.meta.format {
                PixelFormat::Bgra8 => Pixel::BGRA,
                PixelFormat::Rgba8 => Pixel::RGBA,
                PixelFormat::Nv12 => unreachable!(),
            };
            let mut av = Video::new(av_fmt, w, h);
            let dst_stride = av.stride(0);
            let row_bytes = (w as usize) * 4;
            let dst = av.data_mut(0);
            for row in 0..h as usize {
                let s_off = row * src_stride;
                let d_off = row * dst_stride;
                dst[d_off..d_off + row_bytes]
                    .copy_from_slice(&frame.data[s_off..s_off + row_bytes]);
            }
            Ok(av)
        }
        PixelFormat::Nv12 => {
            let mut av = Video::new(Pixel::NV12, w, h);
            let w_usize = w as usize;
            let h_usize = h as usize;
            {
                let dst_y_stride = av.stride(0);
                let dst_y = av.data_mut(0);
                for row in 0..h_usize {
                    let s_off = row * src_stride;
                    let d_off = row * dst_y_stride;
                    dst_y[d_off..d_off + w_usize]
                        .copy_from_slice(&frame.data[s_off..s_off + w_usize]);
                }
            }
            {
                let uv_base = h_usize * src_stride;
                let dst_uv_stride = av.stride(1);
                let dst_uv = av.data_mut(1);
                for row in 0..(h_usize / 2) {
                    let s_off = uv_base + row * src_stride;
                    let d_off = row * dst_uv_stride;
                    dst_uv[d_off..d_off + w_usize]
                        .copy_from_slice(&frame.data[s_off..s_off + w_usize]);
                }
            }
            Ok(av)
        }
    }
}

fn pack_rgba_tight(frame: &Video, width: u32, height: u32) -> Result<Vec<u8>, EmumbleError> {
    let row_bytes = (width as usize)
        .checked_mul(4)
        .ok_or_else(|| MediaError::InvalidFrame("rgba row stride overflow".to_owned()))?;
    let total_bytes = row_bytes
        .checked_mul(height as usize)
        .ok_or_else(|| MediaError::InvalidFrame("rgba buffer size overflow".to_owned()))?;
    let src_stride = frame.stride(0);
    if src_stride < row_bytes {
        return Err(MediaError::InvalidFrame(format!(
            "decoded frame stride {src_stride} < row_bytes {row_bytes}"
        ))
        .into());
    }

    let src = frame.data(0);
    if src_stride == row_bytes && src.len() >= total_bytes {
        return Ok(src[..total_bytes].to_vec());
    }

    let mut out = vec![0u8; total_bytes];
    for row in 0..height as usize {
        let s_off = row * src_stride;
        let d_off = row * row_bytes;
        out[d_off..d_off + row_bytes].copy_from_slice(&src[s_off..s_off + row_bytes]);
    }
    Ok(out)
}
