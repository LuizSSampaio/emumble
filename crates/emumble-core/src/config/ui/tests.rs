use super::*;

#[test]
fn defaults_roundtrip_partial_and_validation() {
    let def = UiSettings::default();
    assert_eq!(def.theme, UiTheme::Dark);
    assert_eq!(def.density, UiDensity::Standard);
    assert_eq!(def.mute_shortcut, None);
    assert_eq!(def.deafen_shortcut, None);
    assert!(!def.minimize_to_tray_on_close);
    assert!(!def.auto_update);
    assert!(def.notifications_enabled);
    assert!(def.toast_notifications);
    assert!(!def.show_mumble_session_summary);
    assert!(!def.show_audio_voice_panel);
    assert!(!def.show_vdo_debug_panel);
    assert!(!def.show_advanced_screen_share);
    assert!(!def.setup_wizard_completed);
    def.validate().expect("default ui valid");

    let full = UiSettings {
        theme: UiTheme::System,
        color_scheme: Some("ocean".to_owned()),
        density: UiDensity::Compact,
        mute_shortcut: Some("Ctrl+M".to_owned()),
        deafen_shortcut: Some("Ctrl+D".to_owned()),
        minimize_to_tray_on_close: true,
        auto_update: true,
        notifications_enabled: false,
        toast_notifications: false,
        show_mumble_session_summary: true,
        show_audio_voice_panel: true,
        show_vdo_debug_panel: true,
        show_advanced_screen_share: true,
        setup_wizard_completed: true,
    };
    let toml_text = toml::to_string_pretty(&full).expect("toml ser");
    assert_eq!(
        toml::from_str::<UiSettings>(&toml_text).expect("toml de"),
        full
    );

    let json_text = serde_json::to_string(&full).expect("json ser");
    assert_eq!(
        serde_json::from_str::<UiSettings>(&json_text).expect("json de"),
        full
    );

    let partial: UiSettings =
        toml::from_str("theme = \"light\"\nfuture_ui_opt = true\n").expect("partial");
    assert_eq!(partial.theme, UiTheme::Light);
    assert_eq!(partial.color_scheme, None);
    assert_eq!(partial.density, UiDensity::Standard);
    assert!(!partial.minimize_to_tray_on_close);
    assert!(!partial.auto_update);
    assert!(partial.notifications_enabled);
    assert!(partial.toast_notifications);
    assert!(!partial.show_mumble_session_summary);
    assert!(!partial.show_audio_voice_panel);
    assert!(!partial.show_vdo_debug_panel);
    assert!(!partial.show_advanced_screen_share);
    assert!(partial.setup_wizard_completed);

    let fresh: UiSettings =
        toml::from_str("setup_wizard_completed = false\n").expect("explicit wizard state");
    assert!(!fresh.setup_wizard_completed);

    let custom: UiSettings =
        toml::from_str("theme = \"dark\"\ncolor_scheme = \"ocean-2\"\n").expect("scheme");
    assert_eq!(custom.color_scheme.as_deref(), Some("ocean-2"));
    custom.validate().expect("valid scheme id");
    let legacy_scheme: UiSettings =
        toml::from_str("theme = \"dark\"\ncustom_theme = \"ocean-2\"\n").expect("legacy");
    assert_eq!(legacy_scheme.color_scheme.as_deref(), Some("ocean-2"));
    let invalid = UiSettings {
        color_scheme: Some("../escape".to_owned()),
        ..UiSettings::default()
    };
    assert!(invalid.validate().is_err());

    let legacy: UiSettings =
        toml::from_str("minimize_to_tray_on_close = true\n").expect("legacy ui");
    assert!(!legacy.auto_update);
    assert!(legacy.notifications_enabled);
    assert!(legacy.toast_notifications);
    assert!(!legacy.show_advanced_screen_share);
    let opt_in: UiSettings = toml::from_str("auto_update = true\n").expect("opt in ui");
    assert!(opt_in.auto_update);
    let muted: UiSettings =
        toml::from_str("notifications_enabled = false\ntoast_notifications = false\n")
            .expect("notification prefs");
    assert!(!muted.notifications_enabled);
    assert!(!muted.toast_notifications);
    let debug: UiSettings = toml::from_str(
        "show_mumble_session_summary = true\nshow_audio_voice_panel = true\nshow_vdo_debug_panel = true\nshow_advanced_screen_share = true\n",
    )
    .expect("debug ui");
    assert!(debug.show_mumble_session_summary);
    assert!(debug.show_audio_voice_panel);
    assert!(debug.show_vdo_debug_panel);
    assert!(debug.show_advanced_screen_share);

    for bad in ["", "   ", "Ctrl\nM", "Ctrl\0D"] {
        let s1 = UiSettings {
            mute_shortcut: Some(bad.to_owned()),
            ..UiSettings::default()
        };
        assert!(s1.validate().is_err());
        let s2 = UiSettings {
            deafen_shortcut: Some(bad.to_owned()),
            ..UiSettings::default()
        };
        assert!(s2.validate().is_err());
    }
}
