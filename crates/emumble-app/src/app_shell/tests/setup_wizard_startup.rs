//! Startup hydration tests for the first-use setup wizard.

use emumble_app::state::SetupWizardStep;

#[test]
fn startup_opens_wizard_for_fresh_profile_and_respects_completed_flag() {
    let fresh = emumble_app::services::StartupConfig {
        paths: None,
        store: None,
        notices: Vec::new(),
    };
    let ui = crate::shell_init::initial_ui_from_startup(&fresh);
    assert!(ui.setup_wizard.open);
    assert_eq!(ui.setup_wizard.step, SetupWizardStep::Welcome);

    let dir = std::env::temp_dir().join(format!(
        "emumble-wizard-startup-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let paths = emumble_core::AppPaths {
        config_dir: dir.join("config"),
        data_dir: dir.join("data"),
        certs_dir: dir.join("certs"),
        logs_dir: dir.join("logs"),
    };
    let mut store = emumble_core::ConfigStore::open(paths.clone()).expect("store");
    let mut settings = store.ui_settings().clone();
    settings.setup_wizard_completed = true;
    store.set_ui_settings(settings).expect("save ui");
    let startup = emumble_app::services::StartupConfig {
        paths: Some(paths),
        store: Some(store),
        notices: Vec::new(),
    };
    let ui = crate::shell_init::initial_ui_from_startup(&startup);
    assert!(!ui.setup_wizard.open);
    let _ = std::fs::remove_dir_all(&dir);
}
