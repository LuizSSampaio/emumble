//! Aspect-preserving thumbnail scaling and bilinear RGBA8 conversion helpers.

use std::sync::Arc;

use super::convert::nv12_to_rgba_tight;
use crate::traits::{CapturedVideoFrame, MediaError, PixelFormat, ThumbnailPreview};

/// Computes aspect-preserving target dimensions bounded by `(max_w, max_h)`.
pub fn scale_dimensions_fit(src_w: u32, src_h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    if src_w == 0 || src_h == 0 || max_w == 0 || max_h == 0 {
        return (1, 1);
    }
    if src_w <= max_w && src_h <= max_h {
        return (src_w, src_h);
    }
    let w_num = u64::from(max_w) * u64::from(src_h);
    let h_num = u64::from(max_h) * u64::from(src_w);
    if w_num <= h_num {
        let dst_h = ((u64::from(src_h) * u64::from(max_w)) / u64::from(src_w)).max(1) as u32;
        (max_w, dst_h)
    } else {
        let dst_w = ((u64::from(src_w) * u64::from(max_h)) / u64::from(src_h)).max(1) as u32;
        (dst_w, max_h)
    }
}

/// Downscales packed `BGRA8` or `RGBA8` frame bytes into tightly packed `RGBA8` [`ThumbnailPreview`].
pub fn raw_packed_to_thumbnail(
    src: &[u8],
    width: u32,
    height: u32,
    stride: u32,
    format: PixelFormat,
    max_w: u32,
    max_h: u32,
) -> Result<ThumbnailPreview, MediaError> {
    if !format.is_packed() {
        return Err(MediaError::InvalidFrame(format!(
            "expected packed format for thumbnail, got {format:?}"
        )));
    }
    let required = format.required_buffer_bytes(width, height, stride)?;
    if src.len() < required {
        return Err(MediaError::InvalidFrame(format!(
            "thumbnail source length {} is smaller than required {required} bytes",
            src.len()
        )));
    }
    let (dst_w, dst_h) = scale_dimensions_fit(width, height, max_w.max(1), max_h.max(1));
    let swap_rb = matches!(format, PixelFormat::Bgra8);
    let rgba = bilinear_resize_to_rgba8(src, width, height, stride, dst_w, dst_h, swap_rb);
    ThumbnailPreview::new(dst_w, dst_h, Arc::from(rgba))
}

/// Converts a raw `BGRA8` buffer into an aspect-preserving `RGBA8` [`ThumbnailPreview`].
pub fn raw_bgra_to_thumbnail(
    src: &[u8],
    width: u32,
    height: u32,
    stride: u32,
    max_w: u32,
    max_h: u32,
) -> Result<ThumbnailPreview, MediaError> {
    raw_packed_to_thumbnail(src, width, height, stride, PixelFormat::Bgra8, max_w, max_h)
}

/// Converts any supported [`CapturedVideoFrame`] into an aspect-preserving `RGBA8` thumbnail.
pub fn frame_to_thumbnail(
    frame: &CapturedVideoFrame,
    max_w: u32,
    max_h: u32,
) -> Result<ThumbnailPreview, MediaError> {
    frame.meta.validate()?;
    match frame.meta.format {
        PixelFormat::Bgra8 | PixelFormat::Rgba8 => raw_packed_to_thumbnail(
            &frame.data,
            frame.meta.width,
            frame.meta.height,
            frame.meta.stride,
            frame.meta.format,
            max_w,
            max_h,
        ),
        PixelFormat::Nv12 => {
            let rgba = nv12_to_rgba_tight(
                &frame.data,
                frame.meta.width,
                frame.meta.height,
                frame.meta.stride,
            )?;
            let stride = PixelFormat::Rgba8.min_row_stride(frame.meta.width)?;
            raw_packed_to_thumbnail(
                &rgba,
                frame.meta.width,
                frame.meta.height,
                stride,
                PixelFormat::Rgba8,
                max_w,
                max_h,
            )
        }
    }
}

fn bilinear_resize_to_rgba8(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    src_stride: u32,
    dst_w: u32,
    dst_h: u32,
    swap_rb: bool,
) -> Vec<u8> {
    let sw = src_w as usize;
    let sh = src_h as usize;
    let stride = src_stride as usize;
    let dw = dst_w as usize;
    let dh = dst_h as usize;
    let mut out = vec![0u8; dw * dh * 4];

    for dy in 0..dh {
        let sy_fp = if dh > 1 && sh > 1 {
            (dy as f32) * ((sh - 1) as f32) / ((dh - 1) as f32)
        } else {
            0.0
        };
        let y0 = (sy_fp.floor() as usize).min(sh - 1);
        let y1 = (y0 + 1).min(sh - 1);
        let wy = sy_fp - (y0 as f32);

        for dx in 0..dw {
            let sx_fp = if dw > 1 && sw > 1 {
                (dx as f32) * ((sw - 1) as f32) / ((dw - 1) as f32)
            } else {
                0.0
            };
            let x0 = (sx_fp.floor() as usize).min(sw - 1);
            let x1 = (x0 + 1).min(sw - 1);
            let wx = sx_fp - (x0 as f32);

            let p00 = &src[y0 * stride + x0 * 4..y0 * stride + x0 * 4 + 4];
            let p10 = &src[y0 * stride + x1 * 4..y0 * stride + x1 * 4 + 4];
            let p01 = &src[y1 * stride + x0 * 4..y1 * stride + x0 * 4 + 4];
            let p11 = &src[y1 * stride + x1 * 4..y1 * stride + x1 * 4 + 4];

            let mut rgba = [0u8; 4];
            for ch in 0..4 {
                let top = f32::from(p00[ch]) * (1.0 - wx) + f32::from(p10[ch]) * wx;
                let bot = f32::from(p01[ch]) * (1.0 - wx) + f32::from(p11[ch]) * wx;
                rgba[ch] = (top * (1.0 - wy) + bot * wy).round().clamp(0.0, 255.0) as u8;
            }
            let dst = &mut out[(dy * dw + dx) * 4..(dy * dw + dx) * 4 + 4];
            if swap_rb {
                dst[0] = rgba[2];
                dst[1] = rgba[1];
                dst[2] = rgba[0];
            } else {
                dst[0] = rgba[0];
                dst[1] = rgba[1];
                dst[2] = rgba[2];
            }
            dst[3] = rgba[3];
        }
    }
    out
}
