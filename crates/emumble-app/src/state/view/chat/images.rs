//! Off-thread decoded inline chat image cache for Rune rendering.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use emumble_mumble::decode_image_data_uri;
use rune::tok;
use rune::{El, Image, ImageCache, ImageLimits, SurfaceFit, Waker, el};

use super::super::super::theme;

const MAX_CACHED_IMAGES: usize = 64;
const IMAGE_WIDTH: f32 = 240.0;
const IMAGE_HEIGHT: f32 = 160.0;
const SCALE: f32 = 2.0;
const MAX_IMAGE_SIDE: u32 = IMAGE_WIDTH as u32 * 2;
const MAX_DECODED_BYTES: u64 = 16 * 1024 * 1024;
const STREAM_ANIMATIONS_OVER_BYTES: u64 = 2 * 1024 * 1024;

fn chat_image_limits() -> ImageLimits {
    ImageLimits::new()
        .with_max_side(MAX_IMAGE_SIDE)
        .with_max_pixels(u64::from(MAX_IMAGE_SIDE) * u64::from(MAX_IMAGE_SIDE))
        .with_max_alloc(MAX_DECODED_BYTES)
        .with_stream_animations_over(STREAM_ANIMATIONS_OVER_BYTES)
}

struct Store {
    cache: Option<ImageCache>,
    images: HashMap<String, Image>,
    order: VecDeque<String>,
}

impl Store {
    fn new() -> Self {
        Self {
            cache: None,
            images: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    fn cache_mut(&mut self) -> &mut ImageCache {
        self.cache
            .get_or_insert_with(|| ImageCache::new(Arc::new(|| {})))
    }

    fn image(&mut self, src: &str) -> Option<Image> {
        if let Some(image) = self.images.get(src) {
            return Some(image.clone());
        }
        let (_mime, bytes) = decode_image_data_uri(src)?;
        let image = self.cache_mut().load_scaled_with_limits(
            bytes,
            IMAGE_WIDTH,
            SCALE,
            chat_image_limits(),
        );
        while self.order.len() >= MAX_CACHED_IMAGES {
            if let Some(old) = self.order.pop_front() {
                self.images.remove(&old);
            }
        }
        self.images.insert(src.to_owned(), image.clone());
        self.order.push_back(src.to_owned());
        Some(image)
    }
}

thread_local! {
    static STORE: RefCell<Store> = RefCell::new(Store::new());
}

/// Installs the Rune waker used by the inline chat image decoder.
pub(super) fn init(waker: Waker) {
    STORE.with(|cell| {
        let mut store = cell.borrow_mut();
        store.cache = Some(ImageCache::new(waker));
        store.images.clear();
        store.order.clear();
    });
}

pub(super) fn render_image(msg_idx: usize, img_idx: usize, src: &str) -> Option<El> {
    let t = theme::current_theme();
    STORE.with(|cell| {
        let mut store = cell.borrow_mut();
        let image = store.image(src)?;
        let pixels = image.pixels().clone();
        Some(
            el().key(format!("chat-image-{msg_idx}-{img_idx}"))
                .w(IMAGE_WIDTH)
                .h(IMAGE_HEIGHT)
                .radius(tok::radius::SM)
                .fill(t.control_track)
                .border(1.0, t.card_border)
                .role("img")
                .label("Chat image")
                .pixels_fit(&pixels, SurfaceFit::Fit),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANIMATED_GIF: &[u8] = &[
        71, 73, 70, 56, 57, 97, 2, 0, 2, 0, 129, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0,
        33, 255, 11, 78, 69, 84, 83, 67, 65, 80, 69, 50, 46, 48, 3, 1, 0, 0, 0, 33, 249, 4, 0, 10,
        0, 0, 0, 44, 0, 0, 0, 0, 2, 0, 2, 0, 0, 2, 2, 132, 81, 0, 33, 249, 4, 0, 10, 0, 0, 0, 44,
        0, 0, 0, 0, 2, 0, 2, 0, 0, 2, 2, 140, 83, 0, 59,
    ];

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
}
