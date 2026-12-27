use emumble_app::state::{AppState, UiAction};
use emumble_core::{BackendCommand, ServerId};

#[test]
fn bookmark_editor_quick_connect_and_settings_validation_errors() {
    let mut state = AppState::default();
    assert!(state.dispatch(UiAction::OpenBookmarks));
    assert!(state.dispatch(UiAction::OpenBookmarkEditor(None)));
    {
        let editor = state.bookmark_editor.as_mut().expect("editor");
        editor.host = "bad host".to_owned();
        editor.username = "alice".to_owned();
    }
    assert!(!state.dispatch(UiAction::SaveBookmarkEditor));
    assert!(
        state
            .bookmark_editor
            .as_ref()
            .and_then(|e| e.error.as_deref())
            .is_some_and(|e| e.contains("host"))
    );

    {
        let editor = state.bookmark_editor.as_mut().expect("editor");
        editor.host = "Voice.Example.ORG".to_owned();
        editor.username = "   ".to_owned();
    }
    assert!(!state.dispatch(UiAction::SaveBookmarkEditor));
    assert!(
        state
            .bookmark_editor
            .as_ref()
            .and_then(|e| e.error.as_deref())
            .is_some_and(|e| e.contains("username"))
    );

    {
        let editor = state.bookmark_editor.as_mut().expect("editor");
        editor.label = "  Friend  ".to_owned();
        editor.host = "Voice.Example.ORG".to_owned();
        editor.port = 64739;
        editor.username = " alice ".to_owned();
        editor.password = "secret".to_owned();
        editor.auto_connect = true;
    }
    assert!(state.dispatch(UiAction::SaveBookmarkEditor));
    assert!(state.bookmark_editor.is_none());
    assert_eq!(state.bookmarks.len(), 1);
    let saved = state.bookmarks[0].clone();
    assert_eq!(saved.label, "Friend");
    assert_eq!(saved.host, "voice.example.org");
    assert_eq!(saved.port, 64739);
    assert_eq!(saved.username, "alice");
    assert_eq!(saved.password.as_deref(), Some("secret"));
    assert!(saved.auto_connect);
    let commands = state.take_pending_commands();
    assert!(matches!(
        commands.as_slice(),
        [BackendCommand::AddBookmark(b)] if *b == saved
    ));

    assert!(state.dispatch(UiAction::OpenBookmarkEditor(Some(saved.id.clone()))));
    state.bookmark_editor.as_mut().expect("editor").label = "Renamed".to_owned();
    assert!(state.dispatch(UiAction::SaveBookmarkEditor));
    let commands = state.take_pending_commands();
    assert!(matches!(
        commands.as_slice(),
        [BackendCommand::UpdateBookmark(b)] if b.label == "Renamed"
    ));

    assert!(!state.dispatch(UiAction::MoveBookmark {
        id: saved.id.clone(),
        offset: 1
    }));
    let missing = ServerId::parse("missing").expect("missing");
    assert!(!state.dispatch(UiAction::DeleteBookmark(missing.clone())));
    assert!(!state.dispatch(UiAction::PingBookmark(missing)));
    let _ = state.take_pending_commands();

    assert!(!state.dispatch(UiAction::ConnectQuick));
    assert!(state.quick_connect.error.is_some());
    state.quick_connect.host = "localhost".to_owned();
    assert!(!state.dispatch(UiAction::ConnectQuick));
    state.quick_connect.username = "bob".to_owned();
    state.quick_connect.password = "pw".to_owned();
    assert!(state.dispatch(UiAction::ConnectQuick));
    assert_eq!(state.quick_connect.error, None);
    let commands = state.take_pending_commands();
    assert!(matches!(
        commands.as_slice(),
        [BackendCommand::Connect {
            bookmark_id: None,
            username,
            password: Some(password),
            ..
        }] if username == "bob" && password == "pw"
    ));

    assert!(state.dispatch(UiAction::OpenSettings));
    let mut draft = state.settings_panel.draft.clone();
    draft.audio.ptt_shortcut = Some("   ".to_owned());
    assert!(state.dispatch(UiAction::UpdateSettingsDraft(Box::new(draft))));
    assert!(!state.dispatch(UiAction::SaveSettings));
    assert!(
        state
            .settings_panel
            .save_error
            .as_deref()
            .is_some_and(|e| e.contains("ptt_shortcut"))
    );
    assert!(state.settings_panel.dirty);
    assert!(state.dispatch(UiAction::ResetSettingsDraft));
    assert!(!state.settings_panel.dirty);
    assert!(state.settings_panel.save_error.is_none());

    assert!(state.dispatch(UiAction::TogglePttCapture));
    assert!(state.settings_panel.ptt_capture_active);
    assert!(state.dispatch(UiAction::CompletePttCapture("  Ctrl+Shift+P  ".to_owned())));
    assert!(!state.settings_panel.ptt_capture_active);
    assert_eq!(
        state.settings_panel.draft.audio.ptt_shortcut.as_deref(),
        Some("Ctrl+Shift+P")
    );
    assert!(state.settings_panel.dirty);
    assert!(state.dispatch(UiAction::ResetSettingsDraft));
    assert!(state.dispatch(UiAction::CompletePttCapture("   ".to_owned())));
    assert_eq!(state.settings_panel.draft.audio.ptt_shortcut, None);
}
