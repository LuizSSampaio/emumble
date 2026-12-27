mod model;
mod store;

#[cfg(test)]
mod tests;

pub use model::{BookmarksFile, DEFAULT_MUMBLE_PORT, ServerBookmark, ServerCredential};
pub use store::BookmarksStore;
