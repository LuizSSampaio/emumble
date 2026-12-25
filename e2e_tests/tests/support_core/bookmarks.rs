use emumble_core::config::ServerBookmark;
use emumble_core::{ConfigStore, IdentityId, Result, ServerId};

// ---------------------------------------------------------------------------
// Server Bookmarks Adapter (F12)
// ---------------------------------------------------------------------------

pub fn new_bookmark(label: &str, host: &str, username: &str) -> Result<ServerBookmark> {
    ServerBookmark::new(label, host, username)
}

pub fn bookmark_with_fields(
    label: &str,
    host: &str,
    port: u16,
    username: &str,
    password: Option<&str>,
    access_tokens: &[&str],
    identity_id: Option<IdentityId>,
    auto_connect: bool,
    last_channel: Option<&[&str]>,
) -> Result<ServerBookmark> {
    let mut b = ServerBookmark::new(label, host, username)?;
    b.port = port;
    b.password = password.map(str::to_owned);
    b.access_tokens = access_tokens.iter().map(|s| (*s).to_owned()).collect();
    b.identity_id = identity_id;
    b.auto_connect = auto_connect;
    b.last_channel = last_channel.map(|segs| segs.iter().map(|s| (*s).to_owned()).collect());
    b.validate()?;
    Ok(b)
}

pub fn add_bookmark(store: &mut ConfigStore, bookmark: ServerBookmark) -> Result<ServerId> {
    let id = bookmark.id.clone();
    store.add_bookmark(bookmark)?;
    Ok(id)
}

pub fn list_bookmarks(store: &ConfigStore) -> &[ServerBookmark] {
    store.bookmarks()
}

pub fn get_bookmark<'a>(store: &'a ConfigStore, id: &ServerId) -> Option<&'a ServerBookmark> {
    store.bookmarks().iter().find(|b| &b.id == id)
}

pub fn update_bookmark(store: &mut ConfigStore, bookmark: ServerBookmark) -> Result<()> {
    store.update_bookmark(bookmark)
}

pub fn reorder_bookmarks(store: &mut ConfigStore, ordered_ids: &[ServerId]) -> Result<()> {
    store.reorder_bookmarks(ordered_ids)
}

pub fn remove_bookmark(store: &mut ConfigStore, id: &ServerId) -> Result<()> {
    store.remove_bookmark(id).map(|_| ())
}
