use super::*;

const ANIMATED_GIF: &[u8] = &[
    71, 73, 70, 56, 57, 97, 2, 0, 2, 0, 129, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 33,
    255, 11, 78, 69, 84, 83, 67, 65, 80, 69, 50, 46, 48, 3, 1, 0, 0, 0, 33, 249, 4, 0, 10, 0, 0, 0,
    44, 0, 0, 0, 0, 2, 0, 2, 0, 0, 2, 2, 132, 81, 0, 33, 249, 4, 0, 10, 0, 0, 0, 44, 0, 0, 0, 0, 2,
    0, 2, 0, 0, 2, 2, 140, 83, 0, 59,
];

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in bytes {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg());
        }
    }
    !crc
}

fn adler32(bytes: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in bytes {
        a = (a + u32::from(byte)) % 65_521;
        b = (b + a) % 65_521;
    }
    (b << 16) | a
}

fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut chunk = Vec::with_capacity(data.len() + 12);
    chunk.extend_from_slice(&(data.len() as u32).to_be_bytes());
    chunk.extend_from_slice(kind);
    chunk.extend_from_slice(data);
    let mut crc_input = kind.to_vec();
    crc_input.extend_from_slice(data);
    chunk.extend_from_slice(&crc32(&crc_input).to_be_bytes());
    chunk
}

fn solid_png(width: u32, height: u32) -> Vec<u8> {
    let raw: Vec<u8> = vec![0u8; (width as usize + 1) * height as usize];
    let mut zlib = vec![0x78, 0x01];
    let chunks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (idx, block) in chunks.iter().enumerate() {
        zlib.push(u8::from(idx + 1 == chunks.len()));
        let len = block.len() as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 0, 0, 0, 0]);

    let mut png = vec![137, 80, 78, 71, 13, 10, 26, 10];
    png.extend_from_slice(&png_chunk(b"IHDR", &ihdr));
    png.extend_from_slice(&png_chunk(b"IDAT", &zlib));
    png.extend_from_slice(&png_chunk(b"IEND", &[]));
    png
}

#[test]
fn chat_image_cache_preserves_animated_gif_frames() {
    let cache = ImageCache::new(Arc::new(|| {}));
    let image = cache.load_scaled_with_limits(
        ANIMATED_GIF.to_vec(),
        IMAGE_WIDTH,
        SCALE,
        chat_image_limits(),
    );
    assert_eq!(image.wait(), Ok([2, 2]));
    assert!(image.is_animated());
    assert_eq!(image.frame_count(), 2);
    assert!(image.duration().is_some_and(|seconds| seconds > 0.0));
}

#[test]
fn chat_image_cache_scales_sources_larger_than_display_bounds() {
    let cache = ImageCache::new(Arc::new(|| {}));
    let image =
        cache.load_scaled_with_limits(solid_png(600, 400), IMAGE_WIDTH, SCALE, chat_image_limits());
    assert_eq!(image.wait(), Ok([480, 320]));
}

#[test]
fn chat_image_limits_allow_screenshots_but_bound_sources() {
    let limits = chat_image_limits();
    assert_eq!(limits.max_side(), MAX_IMAGE_SIDE);
    assert_eq!(limits.max_source_side(), MAX_SOURCE_SIDE);
    assert_eq!(limits.max_source_pixels(), MAX_SOURCE_PIXELS);
    assert_eq!(limits.max_source_alloc(), MAX_SOURCE_BYTES);
}

#[test]
fn viewer_image_keeps_full_resolution_and_animation() {
    let png_uri = emumble_mumble::encode_image_data_uri("image/png", &solid_png(600, 400))
        .expect("png data uri");
    let full = viewer_image(&png_uri).expect("viewer png");
    assert_eq!(full.wait(), Ok([600, 400]));

    let gif_uri =
        emumble_mumble::encode_image_data_uri("image/gif", ANIMATED_GIF).expect("gif data uri");
    let animated = viewer_image(&gif_uri).expect("viewer gif");
    assert_eq!(animated.wait(), Ok([2, 2]));
    assert!(animated.is_animated());
    assert_eq!(animated.frame_count(), 2);
}

#[test]
fn viewer_image_rejects_invalid_uris_and_limits_stay_bounded() {
    assert!(viewer_image("https://evil.test/x.png").is_none());
    assert!(viewer_image("data:image/png;base64,not-valid").is_none());
    let limits = viewer_image_limits();
    assert_eq!(limits.max_side(), MAX_VIEWER_SIDE);
    assert_eq!(limits.max_source_side(), MAX_SOURCE_SIDE);
    assert_eq!(limits.max_source_pixels(), MAX_SOURCE_PIXELS);
    assert_eq!(limits.max_source_alloc(), MAX_SOURCE_BYTES);
}
