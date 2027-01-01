use std::sync::Arc;

use super::frame_to_preview_decoded;
use crate::traits::{CapturedVideoFrame, PixelFormat, VideoFrameMeta};

#[test]
fn bgra_padded_stride_swizzles_and_forces_opaque_alpha() {
    let width = 2u32;
    let height = 2u32;
    let stride = 12u32;
    let mut buf = vec![0xAAu8; (stride * height) as usize];
    // Row 0: (B=10, G=20, R=30, A=0), (B=40, G=50, R=60, A=12)
    buf[0..8].copy_from_slice(&[10, 20, 30, 0, 40, 50, 60, 12]);
    // Row 1: (B=70, G=80, R=90, A=0), (B=100, G=110, R=120, A=5)
    buf[12..20].copy_from_slice(&[70, 80, 90, 0, 100, 110, 120, 5]);
    let meta = VideoFrameMeta::new(width, height, stride, PixelFormat::Bgra8, 42).unwrap();
    let frame = CapturedVideoFrame::new(meta, Arc::from(buf), true, "src-1").unwrap();

    let preview = frame_to_preview_decoded(&frame, 1280, 720).unwrap();
    assert_eq!(preview.width, 2);
    assert_eq!(preview.height, 2);
    assert_eq!(preview.pts_us, 42);
    assert_eq!(
        preview.rgba8.as_ref(),
        &[
            30, 20, 10, 0xFF, 60, 50, 40, 0xFF, 90, 80, 70, 0xFF, 120, 110, 100, 0xFF
        ]
    );
}

#[test]
fn rgba_downscales_preserving_aspect_ratio_and_opaque_alpha() {
    let width = 16u32;
    let height = 8u32;
    let stride = width * 4;
    let mut buf = vec![0u8; (stride * height) as usize];
    for px in buf.as_chunks_mut::<4>().0 {
        *px = [15, 120, 200, 0];
    }
    let meta = VideoFrameMeta::new(width, height, stride, PixelFormat::Rgba8, 99).unwrap();
    let frame = CapturedVideoFrame::new(meta, Arc::from(buf), true, "src-2").unwrap();

    let preview = frame_to_preview_decoded(&frame, 8, 8).unwrap();
    assert_eq!(preview.width, 8);
    assert_eq!(preview.height, 4);
    assert_eq!(preview.pts_us, 99);
    assert!(
        preview
            .rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .all(|px| *px == [15, 120, 200, 0xFF])
    );
}

#[test]
fn nv12_same_size_and_downscale_produce_opaque_rgba() {
    let width = 8u32;
    let height = 4u32;
    let stride = 8u32;
    let mut buf = vec![0u8; (stride * height * 3 / 2) as usize];
    let y_len = (stride * height) as usize;
    buf[..y_len].fill(16);
    buf[y_len..].fill(128);
    let meta = VideoFrameMeta::new(width, height, stride, PixelFormat::Nv12, 77).unwrap();
    let frame = CapturedVideoFrame::new(meta, Arc::from(buf), false, "src-3").unwrap();

    let full = frame_to_preview_decoded(&frame, 16, 16).unwrap();
    assert_eq!((full.width, full.height), (8, 4));
    assert!(full.rgba8.as_chunks::<4>().0.iter().all(|px| px[3] == 0xFF));

    let scaled = frame_to_preview_decoded(&frame, 4, 4).unwrap();
    assert_eq!((scaled.width, scaled.height), (4, 2));
    assert!(
        scaled
            .rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .all(|px| px[3] == 0xFF)
    );
}
