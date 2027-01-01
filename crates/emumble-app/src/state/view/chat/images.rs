//! Off-thread decoded inline chat image and full-resolution viewer caches.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use emumble_mumble::decode_image_data_uri;
use rune::tok;
use rune::{Cursor, El, Image, ImageCache, ImageLimits, SurfaceFit, Waker, el};

use super::super::super::models::ImageViewerAction;
use super::super::super::{AppState, UiAction, theme};

const MAX_CACHED_IMAGES: usize = 64;
const MAX_VIEWER_IMAGES: usize = 8;
const IMAGE_WIDTH: f32 = 240.0;
const IMAGE_HEIGHT: f32 = 160.0;
const SCALE: f32 = 2.0;
const MAX_IMAGE_SIDE: u32 = IMAGE_WIDTH as u32 * 2;
const MAX_DECODED_BYTES: u64 = 16 * 1024 * 1024;
const MAX_VIEWER_SIDE: u32 = 4096;
const MAX_VIEWER_PIXELS: u64 = 16 * 1024 * 1024;
const MAX_VIEWER_DECODED_BYTES: u64 = 64 * 1024 * 1024;
const MAX_SOURCE_SIDE: u32 = 8192;
const MAX_SOURCE_PIXELS: u64 = 16 * 1024 * 1024;
const MAX_SOURCE_BYTES: u64 = MAX_SOURCE_PIXELS * 4;
const STREAM_ANIMATIONS_OVER_BYTES: u64 = 2 * 1024 * 1024;

fn chat_image_limits() -> ImageLimits {
    ImageLimits::new()
        .with_max_side(MAX_IMAGE_SIDE)
        .with_max_pixels(u64::from(MAX_IMAGE_SIDE) * u64::from(MAX_IMAGE_SIDE))
        .with_max_alloc(MAX_DECODED_BYTES)
        .with_max_source_side(MAX_SOURCE_SIDE)
        .with_max_source_pixels(MAX_SOURCE_PIXELS)
        .with_max_source_alloc(MAX_SOURCE_BYTES)
        .with_stream_animations_over(STREAM_ANIMATIONS_OVER_BYTES)
}

fn viewer_image_limits() -> ImageLimits {
    ImageLimits::new()
        .with_max_side(MAX_VIEWER_SIDE)
        .with_max_pixels(MAX_VIEWER_PIXELS)
        .with_max_alloc(MAX_VIEWER_DECODED_BYTES)
        .with_max_source_side(MAX_SOURCE_SIDE)
        .with_max_source_pixels(MAX_SOURCE_PIXELS)
        .with_max_source_alloc(MAX_SOURCE_BYTES)
        .with_stream_animations_over(STREAM_ANIMATIONS_OVER_BYTES)
}

#[derive(Clone)]
struct CachedImage {
    image: Image,
    bytes: Arc<[u8]>,
}

struct Store {
    cache: Option<ImageCache>,
    images: HashMap<String, CachedImage>,
    order: VecDeque<String>,
    viewer_images: HashMap<String, CachedImage>,
    viewer_order: VecDeque<String>,
}

impl Store {
    fn new() -> Self {
        Self {
            cache: None,
            images: HashMap::new(),
            order: VecDeque::new(),
            viewer_images: HashMap::new(),
            viewer_order: VecDeque::new(),
        }
    }

    fn cache_mut(&mut self) -> &mut ImageCache {
        self.cache
            .get_or_insert_with(|| ImageCache::new(Arc::new(|| {})))
    }

    fn insert_bounded(
        map: &mut HashMap<String, CachedImage>,
        order: &mut VecDeque<String>,
        limit: usize,
        src: &str,
        entry: CachedImage,
    ) {
        while order.len() >= limit {
            if let Some(old) = order.pop_front() {
                map.remove(&old);
            }
        }
        map.insert(src.to_owned(), entry);
        order.push_back(src.to_owned());
    }

    fn image(&mut self, src: &str) -> Option<CachedImage> {
        if let Some(entry) = self.images.get(src) {
            return Some(entry.clone());
        }
        let (_mime, bytes) = decode_image_data_uri(src)?;
        let raw: Arc<[u8]> = Arc::from(bytes.clone());
        let image = self.cache_mut().load_scaled_with_limits(
            bytes,
            IMAGE_WIDTH,
            SCALE,
            chat_image_limits(),
        );
        let entry = CachedImage { image, bytes: raw };
        Self::insert_bounded(
            &mut self.images,
            &mut self.order,
            MAX_CACHED_IMAGES,
            src,
            entry.clone(),
        );
        Some(entry)
    }

    fn viewer_image(&mut self, src: &str) -> Option<CachedImage> {
        if let Some(entry) = self.viewer_images.get(src) {
            return Some(entry.clone());
        }
        let (_mime, bytes) = decode_image_data_uri(src)?;
        let raw: Arc<[u8]> = Arc::from(bytes.clone());
        let image = self.cache_mut().load_scaled_with_limits(
            bytes,
            MAX_VIEWER_SIDE as f32,
            1.0,
            viewer_image_limits(),
        );
        let entry = CachedImage { image, bytes: raw };
        Self::insert_bounded(
            &mut self.viewer_images,
            &mut self.viewer_order,
            MAX_VIEWER_IMAGES,
            src,
            entry.clone(),
        );
        Some(entry)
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
        store.viewer_images.clear();
        store.viewer_order.clear();
    });
}

/// Returns a bounded full-resolution decoded handle for the chat image viewer modal.
#[cfg(test)]
pub(super) fn viewer_image(src: &str) -> Option<Image> {
    STORE.with(|cell| cell.borrow_mut().viewer_image(src).map(|entry| entry.image))
}

/// Returns a bounded full-resolution decoded handle and raw bytes for the image viewer modal.
pub(super) fn viewer_image_with_bytes(src: &str) -> Option<(Image, Arc<[u8]>)> {
    STORE.with(|cell| {
        cell.borrow_mut()
            .viewer_image(src)
            .map(|entry| (entry.image, entry.bytes))
    })
}

pub(super) fn render_image(msg_idx: usize, img_idx: usize, sender: &str, src: &str) -> Option<El> {
    let t = theme::current_theme();
    let key = format!("chat-image-{msg_idx}-{img_idx}");
    let src_for_press = src.to_owned();
    let src_for_menu = src.to_owned();
    let sender_for_press = (!sender.is_empty()).then(|| sender.to_owned());
    let sender_for_menu = sender_for_press.clone();
    let return_focus_key = key.clone();
    let return_focus_menu = key.clone();
    STORE.with(|cell| {
        let mut store = cell.borrow_mut();
        let entry = store.image(src)?;
        let pixels = entry.image.pixels().clone();
        let img_el = el()
            .key(key)
            .w(IMAGE_WIDTH)
            .max_w_full()
            .h(IMAGE_HEIGHT)
            .radius(tok::radius::SM)
            .clip_rounded(tok::radius::SM)
            .fill(t.control_track)
            .border(1.0, t.card_border)
            .hover_border(theme::current_accent(4))
            .cursor(Cursor::ZoomIn)
            .help("Click to zoom or rotate image")
            .on_press(move |s: &mut AppState| {
                s.dispatch(UiAction::ImageViewer(ImageViewerAction::Open {
                    src: src_for_press.clone(),
                    sender: sender_for_press.clone(),
                    return_focus_key: return_focus_key.clone(),
                }));
            })
            .role("img")
            .label("Chat image")
            .pixels_fit(&pixels, SurfaceFit::Fit);
        Some(super::super::context_menu::attach_inline_image_menu(
            img_el,
            &entry.image,
            entry.bytes,
            src_for_menu,
            sender_for_menu,
            return_focus_menu,
        ))
    })
}

#[cfg(test)]
#[path = "images/tests.rs"]
mod tests;
