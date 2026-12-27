mod serde_and_validation;
mod store_ops;

use super::{DEFAULT_MUMBLE_PORT, ServerBookmark};
use crate::ids::ServerId;

fn make_bookmark(id: &str, label: &str, host: &str) -> ServerBookmark {
    ServerBookmark {
        id: ServerId::parse(id).expect("valid id"),
        label: label.to_owned(),
        host: host.to_owned(),
        port: DEFAULT_MUMBLE_PORT,
        username: "alice".to_owned(),
        password: None,
        saved_credentials: Vec::new(),
        access_tokens: Vec::new(),
        identity_id: None,
        auto_connect: false,
        last_channel: None,
    }
}
