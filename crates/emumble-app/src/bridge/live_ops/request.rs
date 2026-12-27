//! Building a validated [`MumbleConnectRequest`] from UI connect parameters.

use emumble_core::{IdentityId, ServerBookmark, ServerEndpointKey, ServerId};
use emumble_mumble::MumbleConnectRequest;

pub(super) fn build_connect_request(
    endpoint: ServerEndpointKey,
    username: String,
    password: Option<String>,
    mut identity_id: Option<IdentityId>,
    bookmark_id: Option<&ServerId>,
    bookmark: Option<&ServerBookmark>,
) -> MumbleConnectRequest {
    let mut access_tokens = Vec::new();
    let password = password.filter(|value| !value.is_empty());
    if let Some(bookmark) = bookmark
        && bookmark_id.is_some()
    {
        access_tokens = bookmark.access_tokens.clone();
        if identity_id.is_none() {
            identity_id = bookmark.identity_id.clone();
        }
    }

    let mut request = MumbleConnectRequest::new(endpoint, username);
    if let Some(password) = password {
        request = request.with_password(password);
    }
    if !access_tokens.is_empty() {
        request = request.with_access_tokens(access_tokens);
    }
    if let Some(identity_id) = identity_id {
        request = request.with_identity(identity_id);
    }
    request
}

#[cfg(test)]
mod tests {
    use super::*;
    use emumble_core::config::ServerCredential;

    fn bookmark() -> ServerBookmark {
        let mut bm = ServerBookmark::new("Server", "voice.example.org", "alice").unwrap();
        bm.password = Some("base-secret".to_owned());
        bm.access_tokens = vec!["token-1".to_owned()];
        bm.saved_credentials = vec![
            ServerCredential::new("bob", None),
            ServerCredential::new("SuperUser", Some("super-secret".to_owned())),
        ];
        bm
    }

    #[test]
    fn explicit_passwords_are_never_overridden_by_bookmark_storage() {
        let bm = bookmark();
        let endpoint = ServerEndpointKey::new("voice.example.org", 64738).unwrap();

        let passwordless = build_connect_request(
            endpoint.clone(),
            "alice".to_owned(),
            None,
            None,
            Some(&bm.id),
            Some(&bm),
        );
        assert_eq!(passwordless.password, None);
        assert_eq!(passwordless.access_tokens, vec!["token-1".to_owned()]);

        let empty = build_connect_request(
            endpoint.clone(),
            "bob".to_owned(),
            Some(String::new()),
            None,
            Some(&bm.id),
            Some(&bm),
        );
        assert_eq!(empty.password, None);

        let superuser = build_connect_request(
            endpoint,
            "SuperUser".to_owned(),
            Some("super-secret".to_owned()),
            None,
            Some(&bm.id),
            Some(&bm),
        );
        assert_eq!(superuser.password.as_deref(), Some("super-secret"));
        assert_eq!(superuser.access_tokens, vec!["token-1".to_owned()]);
    }

    #[test]
    fn quick_connect_does_not_read_bookmark_credentials() {
        let bm = bookmark();
        let endpoint = ServerEndpointKey::new("voice.example.org", 64738).unwrap();
        let request =
            build_connect_request(endpoint, "carol".to_owned(), None, None, None, Some(&bm));
        assert_eq!(request.password, None);
        assert!(request.access_tokens.is_empty());
    }
}
