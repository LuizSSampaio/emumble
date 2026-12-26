//! Pixel format normalization and conversion helpers for captured video frames.

use crate::traits::{MediaError, PixelFormat};

pub use super::thumbnail::{
    frame_to_thumbnail, raw_bgra_to_thumbnail, raw_packed_to_thumbnail, scale_dimensions_fit,
};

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
    let stride = src_stride as usize;
    let rows = height as usize;
    let mut out = vec![0u8; row_bytes * rows];
    for y in 0..rows {
        let src_off = y * stride;
        let dst_off = y * row_bytes;
        out[dst_off..dst_off + row_bytes].copy_from_slice(&src[src_off..src_off + row_bytes]);
    }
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
            let y_val = i32::from(y_row[x]) - 16;
            let uv_idx = (x / 2) * 2;
            let u_val = i32::from(uv_row[uv_idx]) - 128;
            let v_val = i32::from(uv_row[uv_idx + 1]) - 128;
            let c = y_val.max(0) * 298;
            let r = ((c + 409 * v_val + 128) >> 8).clamp(0, 255) as u8;
            let g = ((c - 100 * u_val - 208 * v_val + 128) >> 8).clamp(0, 255) as u8;
            let b = ((c + 516 * u_val + 128) >> 8).clamp(0, 255) as u8;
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
