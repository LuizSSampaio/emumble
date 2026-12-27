use emumble_app::state::{AppState, UiAction};
use emumble_core::BackendCommand;

#[test]
fn bookmark_editor_saves_and_edits_multiple_saved_usernames() {
    let mut state = AppState::default();
    assert!(state.dispatch(UiAction::OpenBookmarks));
    assert!(state.dispatch(UiAction::OpenBookmarkEditor(None)));
    {
        let editor = state.bookmark_editor.as_mut().expect("editor");
        editor.label = "Guild".to_owned();
        editor.host = "voice.example.org".to_owned();
        editor.port = 64740;
        editor.username = "alice".to_owned();
        editor.password = "alice-pw".to_owned();
    }
    assert!(state.dispatch(UiAction::AddBookmarkCredential));
    {
        let editor = state.bookmark_editor.as_mut().expect("editor");
        editor.saved_credentials[0].username = "bob".to_owned();
        editor.saved_credentials[0].password = "bob-pw".to_owned();
    }
    assert!(state.dispatch(UiAction::AddBookmarkCredential));
    {
        let editor = state.bookmark_editor.as_mut().expect("editor");
        editor.saved_credentials[1].username = "carol".to_owned();
    }
    assert!(state.dispatch(UiAction::SaveBookmarkEditor));
    assert!(state.bookmark_editor.is_none());
    assert_eq!(state.bookmarks.len(), 1);
    let bookmark = state.bookmarks[0].clone();
    assert_eq!(bookmark.username, "alice");
    assert_eq!(bookmark.password.as_deref(), Some("alice-pw"));
    assert_eq!(bookmark.saved_credentials.len(), 2);
    assert_eq!(bookmark.saved_credentials[0].username, "bob");
    assert_eq!(
        bookmark.saved_credentials[0].password.as_deref(),
        Some("bob-pw")
    );
    assert_eq!(bookmark.saved_credentials[1].username, "carol");
    assert_eq!(bookmark.saved_credentials[1].password, None);
    let commands = state.take_pending_commands();
    assert!(matches!(
        commands.as_slice(),
        [BackendCommand::AddBookmark(saved)] if *saved == bookmark
    ));

    // Re-open the bookmark and confirm all usernames load, then remove one and save.
    assert!(state.dispatch(UiAction::OpenBookmarkEditor(Some(bookmark.id.clone()))));
    assert_eq!(
        state
            .bookmark_editor
            .as_ref()
            .expect("editor")
            .saved_credentials
            .len(),
        2
    );
    assert!(state.dispatch(UiAction::RemoveBookmarkCredential(0)));
    assert!(!state.dispatch(UiAction::RemoveBookmarkCredential(5)));
    assert!(state.dispatch(UiAction::ToggleBookmarkAutoConnect));
    assert!(state.dispatch(UiAction::SaveBookmarkEditor));
    let updated = state.bookmarks[0].clone();
    assert!(updated.auto_connect);
    assert_eq!(updated.saved_credentials.len(), 1);
    assert_eq!(updated.saved_credentials[0].username, "carol");
    let commands = state.take_pending_commands();
    assert!(matches!(
        commands.as_slice(),
        [BackendCommand::UpdateBookmark(saved)] if *saved == updated
    ));
}

#[test]
fn bookmark_editor_rejects_duplicate_usernames_empty_saved_username_and_bad_port() {
    let mut state = AppState::default();
    assert!(state.dispatch(UiAction::OpenBookmarks));
    assert!(state.dispatch(UiAction::OpenBookmarkEditor(None)));
    {
        let editor = state.bookmark_editor.as_mut().expect("editor");
        editor.host = "voice.example.org".to_owned();
        editor.port = 0;
        editor.username = "alice".to_owned();
    }
    assert!(!state.dispatch(UiAction::SaveBookmarkEditor));
    assert!(
        state
            .bookmark_editor
            .as_ref()
            .and_then(|e| e.error.as_deref())
            .is_some_and(|e| e.contains("port"))
    );

    {
        let editor = state.bookmark_editor.as_mut().expect("editor");
        editor.port = 64738;
        assert!(state.dispatch(UiAction::AddBookmarkCredential));
        let editor = state.bookmark_editor.as_mut().expect("editor");
        editor.saved_credentials[0].username = "alice".to_owned();
        editor.saved_credentials[0].password = "other".to_owned();
    }
    assert!(!state.dispatch(UiAction::SaveBookmarkEditor));
    assert!(
        state
            .bookmark_editor
            .as_ref()
            .and_then(|e| e.error.as_deref())
            .is_some_and(|e| e.contains("more than once"))
    );

    {
        let editor = state.bookmark_editor.as_mut().expect("editor");
        editor.saved_credentials[0].username = "   ".to_owned();
        editor.saved_credentials[0].password = "orphan".to_owned();
    }
    assert!(!state.dispatch(UiAction::SaveBookmarkEditor));
    assert!(
        state
            .bookmark_editor
            .as_ref()
            .and_then(|e| e.error.as_deref())
            .is_some_and(|e| e.contains("saved username"))
    );
}

#[test]
fn connect_bookmark_credential_uses_each_saved_password_and_quick_connect_port() {
    let mut state = AppState::default();
    assert!(state.dispatch(UiAction::OpenBookmarks));
    assert!(state.dispatch(UiAction::OpenBookmarkEditor(None)));
    {
        let editor = state.bookmark_editor.as_mut().expect("editor");
        editor.host = "voice.example.org".to_owned();
        editor.port = 64740;
        editor.username = "alice".to_owned();
        editor.password = "alice-pw".to_owned();
    }
    assert!(state.dispatch(UiAction::AddBookmarkCredential));
    {
        let editor = state.bookmark_editor.as_mut().expect("editor");
        editor.saved_credentials[0].username = "bob".to_owned();
        editor.saved_credentials[0].password = "bob-pw".to_owned();
    }
    assert!(state.dispatch(UiAction::SaveBookmarkEditor));
    let bookmark = state.bookmarks[0].clone();
    let _ = state.take_pending_commands();

    assert!(state.dispatch(UiAction::ConnectBookmarkCredential {
        id: bookmark.id.clone(),
        index: 1,
    }));
    let commands = state.take_pending_commands();
    assert!(matches!(
        commands.as_slice(),
        [BackendCommand::Connect {
            bookmark_id: Some(id),
            username,
            password: Some(password),
            ..
        }] if *id == bookmark.id && username == "bob" && password == "bob-pw"
    ));
    assert!(!state.bookmarks_open);

    assert!(!state.dispatch(UiAction::ConnectBookmarkCredential {
        id: bookmark.id.clone(),
        index: 9,
    }));
    assert!(state.take_pending_commands().is_empty());

    state.quick_connect.host = "localhost".to_owned();
    state.quick_connect.port = 64739;
    state.quick_connect.username = "carol".to_owned();
    state.quick_connect.password = "carol-pw".to_owned();
    assert!(state.dispatch(UiAction::ConnectQuick));
    let commands = state.take_pending_commands();
    assert!(matches!(
        commands.as_slice(),
        [BackendCommand::Connect {
            bookmark_id: None,
            endpoint,
            username,
            password: Some(password),
            ..
        }] if endpoint.port() == 64739
            && endpoint.host() == "localhost"
            && username == "carol"
            && password == "carol-pw"
    ));

    let debug = format!("{state:?}");
    assert!(
        !debug.contains("carol-pw"),
        "state debug leaked secret: {debug}"
    );
}
