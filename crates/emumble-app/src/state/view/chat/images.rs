//! Off-thread decoded inline chat image cache for Rune rendering.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use emumble_mumble::decode_image_data_uri;
use rune::tok;
use rune::{El, Image, ImageCache, SurfaceFit, Waker, el};

use super::super::super::theme;

const MAX_CACHED_IMAGES: usize = 64;
const IMAGE_WIDTH: f32 = 240.0;
const IMAGE_HEIGHT: f32 = 160.0;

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
        let image = self.cache_mut().load_scaled(bytes, IMAGE_WIDTH, 2.0);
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
