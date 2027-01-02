//! Pixel format normalization, thumbnail scaling, and live preview conversion helpers.

use std::sync::Arc;

use crate::traits::{
    CapturedVideoFrame, DecodedVideoFrame, MediaError, PixelFormat, ThumbnailPreview,
};

#[cfg(test)]
mod tests;

/// Copies `rows` of `row_bytes` from `src` (with `src_stride`) into `dst` (with `dst_stride`).
pub(crate) fn copy_strided_rows(
    src: &[u8],
    src_stride: usize,
    dst: &mut [u8],
    dst_stride: usize,
    row_bytes: usize,
    rows: usize,
) {
    for row in 0..rows {
        let s_off = row * src_stride;
        let d_off = row * dst_stride;
        dst[d_off..d_off + row_bytes].copy_from_slice(&src[s_off..s_off + row_bytes]);
    }
}

/// Converts a single BT.601 studio-range `(Y, U, V)` sample triple to `(R, G, B)`.
#[inline]
fn yuv_to_rgb(y: u8, u: u8, v: u8) -> (u8, u8, u8) {
    let y_val = i32::from(y) - 16;
    let u_val = i32::from(u) - 128;
    let v_val = i32::from(v) - 128;
    let c = y_val.max(0) * 298;
    let r = ((c + 409 * v_val + 128) >> 8).clamp(0, 255) as u8;
    let g = ((c - 100 * u_val - 208 * v_val + 128) >> 8).clamp(0, 255) as u8;
    let b = ((c + 516 * u_val + 128) >> 8).clamp(0, 255) as u8;
    (r, g, b)
}

/// Normalizes a `BGRA8` buffer with arbitrary row stride into tightly packed `BGRA8` (`width * 4`).
pub fn normalize_bgra_stride(
    src: &[u8],
    width: u32,
    height: u32,
    src_stride: u32,
) -> Result<Vec<u8>, MediaError> {
    let required = PixelFormat::Bgra8.required_buffer_bytes(width, height, src_stride)?;
    if src.len() < required {
        return Err(MediaError::InvalidFrame(format!(
            "bgra source length {} is smaller than required {required} bytes",
            src.len()
        )));
    }
    let row_bytes = (width as usize) * 4;
    let rows = height as usize;
    let mut out = vec![0u8; row_bytes * rows];
    copy_strided_rows(
        src,
        src_stride as usize,
        &mut out,
        row_bytes,
        row_bytes,
        rows,
    );
    Ok(out)
}

/// Sets every alpha byte to `0xFF` in a tightly packed `BGRA`/`BGRx` buffer.
pub fn bgrx_to_bgra_in_place(bgra: &mut [u8]) {
    for px in bgra.as_chunks_mut::<4>().0 {
        px[3] = 0xFF;
    }
}

/// Normalizes a `BGRx` buffer with arbitrary row stride into tightly packed opaque `BGRA8`.
pub fn normalize_bgrx_to_bgra(
    src: &[u8],
    width: u32,
    height: u32,
    src_stride: u32,
) -> Result<Vec<u8>, MediaError> {
    let mut out = normalize_bgra_stride(src, width, height, src_stride)?;
    bgrx_to_bgra_in_place(&mut out);
    Ok(out)
}

/// Converts an `RGBA8` buffer with arbitrary row stride into tightly packed `BGRA8`.
pub fn rgba_to_bgra_tight(
    src: &[u8],
    width: u32,
    height: u32,
    src_stride: u32,
) -> Result<Vec<u8>, MediaError> {
    let required = PixelFormat::Rgba8.required_buffer_bytes(width, height, src_stride)?;
    if src.len() < required {
        return Err(MediaError::InvalidFrame(format!(
            "rgba source length {} is smaller than required {required} bytes",
            src.len()
        )));
    }
    let row_bytes = (width as usize) * 4;
    let stride = src_stride as usize;
    let rows = height as usize;
    let mut out = vec![0u8; row_bytes * rows];
    for y in 0..rows {
        let src_row = &src[y * stride..y * stride + row_bytes];
        let dst_row = &mut out[y * row_bytes..y * row_bytes + row_bytes];
        for (s, d) in src_row
            .as_chunks::<4>()
            .0
            .iter()
            .zip(dst_row.as_chunks_mut::<4>().0)
        {
            d[0] = s[2];
            d[1] = s[1];
            d[2] = s[0];
            d[3] = s[3];
        }
    }
    Ok(out)
}

/// Converts an `NV12` (Y + interleaved UV) buffer into tightly packed `BGRA8`.
pub fn nv12_to_bgra_tight(
    src: &[u8],
    width: u32,
    height: u32,
    src_stride: u32,
) -> Result<Vec<u8>, MediaError> {
    nv12_to_packed4(src, width, height, src_stride, false)
}

/// Converts an `NV12` (Y + interleaved UV) buffer into tightly packed `RGBA8`.
pub fn nv12_to_rgba_tight(
    src: &[u8],
    width: u32,
    height: u32,
    src_stride: u32,
) -> Result<Vec<u8>, MediaError> {
    nv12_to_packed4(src, width, height, src_stride, true)
}

fn nv12_to_packed4(
    src: &[u8],
    width: u32,
    height: u32,
    src_stride: u32,
    rgba_order: bool,
) -> Result<Vec<u8>, MediaError> {
    let required = PixelFormat::Nv12.required_buffer_bytes(width, height, src_stride)?;
    if src.len() < required {
        return Err(MediaError::InvalidFrame(format!(
            "nv12 source length {} is smaller than required {required} bytes",
            src.len()
        )));
    }
    let w = width as usize;
    let h = height as usize;
    let stride = src_stride as usize;
    let uv_base = stride * h;
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        let y_row = &src[y * stride..y * stride + w];
        let uv_row = &src[uv_base + (y / 2) * stride..uv_base + (y / 2) * stride + w];
        let dst_row = &mut out[y * w * 4..(y + 1) * w * 4];
        for x in 0..w {
            let uv_idx = (x / 2) * 2;
            let (r, g, b) = yuv_to_rgb(y_row[x], uv_row[uv_idx], uv_row[uv_idx + 1]);
            let px = &mut dst_row[x * 4..x * 4 + 4];
            if rgba_order {
                px[0] = r;
                px[1] = g;
                px[2] = b;
            } else {
                px[0] = b;
                px[1] = g;
                px[2] = r;
            }
            px[3] = 0xFF;
        }
    }
    Ok(out)
}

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
    frame.validate()?;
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

/// Converts a captured video frame into a tightly packed opaque `RGBA8` [`DecodedVideoFrame`]
/// bounded by `(max_w, max_h)` using fast integer sampling for low-overhead live previews.
pub fn frame_to_preview_decoded(
    frame: &CapturedVideoFrame,
    max_w: u32,
    max_h: u32,
) -> Result<DecodedVideoFrame, MediaError> {
    frame.validate()?;
    let src_w = frame.meta.width;
    let src_h = frame.meta.height;
    let stride = frame.meta.stride;
    let (dst_w, dst_h) = scale_dimensions_fit(src_w, src_h, max_w.max(1), max_h.max(1));

    let rgba = match frame.meta.format {
        PixelFormat::Bgra8 => {
            packed_to_rgba_opaque(&frame.data, src_w, src_h, stride, dst_w, dst_h, true)
        }
        PixelFormat::Rgba8 => {
            packed_to_rgba_opaque(&frame.data, src_w, src_h, stride, dst_w, dst_h, false)
        }
        PixelFormat::Nv12 if dst_w == src_w && dst_h == src_h => {
            nv12_to_rgba_tight(&frame.data, src_w, src_h, stride)?
        }
        PixelFormat::Nv12 => nv12_sampled_to_rgba(&frame.data, src_w, src_h, stride, dst_w, dst_h),
    };

    DecodedVideoFrame::new(dst_w, dst_h, Arc::from(rgba), frame.meta.pts_us)
}

fn packed_to_rgba_opaque(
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

    if dw == sw && dh == sh {
        for y in 0..sh {
            let src_row = &src[y * stride..y * stride + sw * 4];
            let dst_row = &mut out[y * dw * 4..(y + 1) * dw * 4];
            if swap_rb {
                for (s, d) in src_row
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(dst_row.as_chunks_mut::<4>().0)
                {
                    d[0] = s[2];
                    d[1] = s[1];
                    d[2] = s[0];
                    d[3] = 0xFF;
                }
            } else {
                dst_row.copy_from_slice(src_row);
                bgrx_to_bgra_in_place(dst_row);
            }
        }
        return out;
    }

    for dy in 0..dh {
        let sy = (dy * sh) / dh;
        let src_row = &src[sy * stride..sy * stride + sw * 4];
        let dst_row = &mut out[dy * dw * 4..(dy + 1) * dw * 4];
        for (dx, d) in dst_row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let sx = (dx * sw) / dw;
            let s = &src_row[sx * 4..sx * 4 + 4];
            if swap_rb {
                d[0] = s[2];
                d[1] = s[1];
                d[2] = s[0];
            } else {
                d[0] = s[0];
                d[1] = s[1];
                d[2] = s[2];
            }
            d[3] = 0xFF;
        }
    }
    out
}

fn nv12_sampled_to_rgba(
    src: &[u8],
    src_w: u32,
    src_h: u32,
    src_stride: u32,
    dst_w: u32,
    dst_h: u32,
) -> Vec<u8> {
    let sw = src_w as usize;
    let sh = src_h as usize;
    let stride = src_stride as usize;
    let dw = dst_w as usize;
    let dh = dst_h as usize;
    let uv_base = stride * sh;
    let mut out = vec![0u8; dw * dh * 4];

    for dy in 0..dh {
        let sy = (dy * sh) / dh;
        let y_row = &src[sy * stride..sy * stride + sw];
        let uv_row = &src[uv_base + (sy / 2) * stride..uv_base + (sy / 2) * stride + sw];
        let dst_row = &mut out[dy * dw * 4..(dy + 1) * dw * 4];
        for (dx, d) in dst_row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let sx = (dx * sw) / dw;
            let uv_idx = (sx / 2) * 2;
            let (r, g, b) = yuv_to_rgb(y_row[sx], uv_row[uv_idx], uv_row[uv_idx + 1]);
            d[0] = r;
            d[1] = g;
            d[2] = b;
            d[3] = 0xFF;
        }
    }
    out
}
