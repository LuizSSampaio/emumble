//! Integration test suite for FFmpeg probing, H.264/VP8 round-trip, keyframe, and resize.

mod probe;
mod resize_and_keyframe;
mod roundtrip_h264_vp8;

use std::sync::Arc;

use emumble_media::{CapturedVideoFrame, PixelFormat, VideoFrameMeta};

pub(crate) fn make_quadrant_bgra_frame(
    width: u32,
    height: u32,
    pts_us: u64,
    frame_idx: u32,
) -> CapturedVideoFrame {
    let stride = width * 4;
    let mut bgra = vec![0u8; (stride * height) as usize];
    let shift = ((frame_idx % 4) * 5) as u8;

    for y in 0..height {
        for x in 0..width {
            let left = x < width / 2;
            let top = y < height / 2;
            let (r, g, b) = match (top, left) {
                (true, true) => (220 - shift, 24 + shift, 24),
                (true, false) => (24, 220 - shift, 24 + shift),
                (false, true) => (24 + shift, 24, 220 - shift),
                (false, false) => (220 - shift, 220 - shift, 24),
            };
            let idx = (y * stride + x * 4) as usize;
            bgra[idx] = b;
            bgra[idx + 1] = g;
            bgra[idx + 2] = r;
            bgra[idx + 3] = 255;
        }
    }

    let meta = VideoFrameMeta::new(width, height, stride, PixelFormat::Bgra8, pts_us)
        .expect("valid test frame metadata");
    CapturedVideoFrame::new(meta, Arc::from(bgra), true, "test-screen-0")
        .expect("valid test captured frame")
}

pub(crate) fn assert_quadrant_colors(rgba8: &[u8], width: u32, height: u32) {
    assert_eq!(rgba8.len(), (width * height * 4) as usize);

    let sample_points = [
        (width / 4, height / 4, [220i32, 24, 24]),
        (3 * width / 4, height / 4, [24, 220, 24]),
        (width / 4, 3 * height / 4, [24, 24, 220]),
        (3 * width / 4, 3 * height / 4, [220, 220, 24]),
    ];

    for (cx, cy, expected) in sample_points {
        let mut total_err = 0i32;
        let mut count = 0i32;
        for dy in -2i32..=2 {
            for dx in -2i32..=2 {
                let x = (cx as i32 + dx).clamp(0, width as i32 - 1) as u32;
                let y = (cy as i32 + dy).clamp(0, height as i32 - 1) as u32;
                let idx = ((y * width + x) * 4) as usize;
                for c in 0..3 {
                    total_err += (i32::from(rgba8[idx + c]) - expected[c]).abs();
                }
                count += 3;
            }
        }
        let mean_err = total_err as f32 / count as f32;
        assert!(
            mean_err < 35.0,
            "quadrant ({cx},{cy}) color drift too high: mean channel error {mean_err:.2} (expected {expected:?})"
        );
    }
}

pub(crate) fn has_annexb_start_code(data: &[u8]) -> bool {
    data.starts_with(&[0, 0, 0, 1]) || data.starts_with(&[0, 0, 1])
}

pub(crate) fn has_h264_sps_and_pps(data: &[u8]) -> (bool, bool) {
    let mut has_sps = false;
    let mut has_pps = false;
    let mut i = 0usize;
    while i + 3 < data.len() {
        if data[i] == 0 && data[i + 1] == 0 {
            let nal_off = if data[i + 2] == 1 {
                Some(i + 3)
            } else if i + 4 < data.len() && data[i + 2] == 0 && data[i + 3] == 1 {
                Some(i + 4)
            } else {
                None
            };
            if let Some(off) = nal_off {
                if off < data.len() {
                    match data[off] & 0x1f {
                        7 => has_sps = true,
                        8 => has_pps = true,
                        _ => {}
                    }
                }
                i = off + 1;
                continue;
            }
        }
        i += 1;
    }
    (has_sps, has_pps)
}
