//! Fast aspect-preserving `RGBA8` preview conversion for local screen-share tiles.

use std::sync::Arc;

use super::convert::nv12_to_rgba_tight;
use super::thumbnail::scale_dimensions_fit;
use crate::traits::{CapturedVideoFrame, DecodedVideoFrame, MediaError, PixelFormat};

#[cfg(test)]
mod tests;

/// Converts a captured video frame into a tightly packed opaque `RGBA8` [`DecodedVideoFrame`]
/// bounded by `(max_w, max_h)` using fast integer sampling for low-overhead live previews.
pub fn frame_to_preview_decoded(
    frame: &CapturedVideoFrame,
    max_w: u32,
    max_h: u32,
) -> Result<DecodedVideoFrame, MediaError> {
    frame.meta.validate()?;
    let required = frame.meta.required_buffer_bytes()?;
    if frame.data.len() < required {
        return Err(MediaError::InvalidFrame(format!(
            "preview source length {} is smaller than required {required} bytes",
            frame.data.len()
        )));
    }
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
                for d in dst_row.as_chunks_mut::<4>().0 {
                    d[3] = 0xFF;
                }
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
            let y_val = i32::from(y_row[sx]) - 16;
            let uv_idx = (sx / 2) * 2;
            let u_val = i32::from(uv_row[uv_idx]) - 128;
            let v_val = i32::from(uv_row[uv_idx + 1]) - 128;
            let c = y_val.max(0) * 298;
            d[0] = ((c + 409 * v_val + 128) >> 8).clamp(0, 255) as u8;
            d[1] = ((c - 100 * u_val - 208 * v_val + 128) >> 8).clamp(0, 255) as u8;
            d[2] = ((c + 516 * u_val + 128) >> 8).clamp(0, 255) as u8;
            d[3] = 0xFF;
        }
    }
    out
}
