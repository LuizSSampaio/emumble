use std::path::Path;

use super::library::theme_file_path;
use super::*;
use crate::config::themes::model::CURRENT_THEME_SCHEMA_VERSION;

fn sample_theme(id: &str, name: &str, appearance: ThemeAppearance) -> CustomTheme {
    let mut colors = ThemeColors::default();
    for &(key, _) in ThemeColors::FIELDS {
        *colors.get_mut(key).expect("field") = "#112233".to_owned();
    }
    CustomTheme {
        schema_version: CURRENT_THEME_SCHEMA_VERSION,
        id: id.to_owned(),
        name: name.to_owned(),
        appearance,
        colors,
        accents: vec!["#ff0000".to_owned(); ACCENT_COUNT],
    }
}

#[test]
fn custom_theme_json_roundtrip_and_schema_defaults() {
    let theme = sample_theme("ocean", "Ocean", ThemeAppearance::Light);
    theme.validate().expect("valid theme");
    let json = theme.to_json_string().expect("serialize");
    let parsed = CustomTheme::from_json_str(&json, Path::new("ocean.json")).expect("parse");
    assert_eq!(parsed, theme);
    assert!(json.contains("\"schema_version\": 1"));
    assert!(json.contains("\"appearance\": \"light\""));
    assert!(json.contains("\"bg\": \"#112233\""));

    let minimal = r##"{
        "id": "dusk",
        "name": "Dusk",
        "colors": {
            "bg": "#000", "card": "#111", "card_border": "#222",
            "text": "#fff", "text_secondary": "#ccc", "separator": "#333",
            "control_track": "#444", "control_off": "#555", "indicator": "#666",
            "knob": "#777", "hover": "#888", "press": "#999",
            "shadow": "#aaa", "shadow_soft": "#bbb", "edge": "#ccc",
            "knob_shadow": "#ddd"
        },
        "accents": ["#f00", "#0f0", "#00f", "#ff0", "#0ff", "#f0f"]
    }"##;
    let parsed =
        CustomTheme::from_json_str(minimal, Path::new("dusk.json")).expect("parse minimal");
    assert_eq!(parsed.schema_version, CURRENT_THEME_SCHEMA_VERSION);
    assert_eq!(parsed.appearance, ThemeAppearance::Dark);
    assert_eq!(parsed.accents.len(), ACCENT_COUNT);
    assert_eq!(parsed.colors.text, "#fff");
}

#[test]
fn custom_theme_validation_rejects_invalid_fields() {
    for bad_id in ["", "Ocean", "-ocean", "ocean/../x", &"a".repeat(49)] {
        let mut theme = sample_theme("ocean", "Ocean", ThemeAppearance::Dark);
        theme.id = bad_id.to_owned();
        assert!(theme.validate().is_err(), "id {bad_id:?} should fail");
    }
    for bad_name in ["", " Ocean", "Ocean ", &"a".repeat(65), "a\nb"] {
        let mut theme = sample_theme("ocean", "Ocean", ThemeAppearance::Dark);
        theme.name = bad_name.to_owned();
        assert!(theme.validate().is_err(), "name {bad_name:?} should fail");
    }
    for bad_color in ["", "112233", "#12", "#12345", "#1234567", "#gggggg"] {
        let mut theme = sample_theme("ocean", "Ocean", ThemeAppearance::Dark);
        theme.colors.bg = bad_color.to_owned();
        assert!(theme.validate().is_err(), "color {bad_color:?} should fail");
    }
    let mut theme = sample_theme("ocean", "Ocean", ThemeAppearance::Dark);
    theme.accents.pop();
    assert!(theme.validate().is_err());
    let mut theme = sample_theme("ocean", "Ocean", ThemeAppearance::Dark);
    theme.accents[0] = "not-a-color".to_owned();
    assert!(theme.validate().is_err());
    let mut theme = sample_theme("ocean", "Ocean", ThemeAppearance::Dark);
    theme.schema_version = CURRENT_THEME_SCHEMA_VERSION + 1;
    assert!(theme.validate().is_err());

    let future = r##"{"schema_version": 99, "id": "x", "name": "X"}"##;
    assert!(CustomTheme::from_json_str(future, Path::new("x.json")).is_err());
    assert!(CustomTheme::from_json_str("{bad json", Path::new("x.json")).is_err());
    assert!(validate_hex_color("bg", "#aabbcc").is_ok());
    assert!(validate_hex_color("bg", "#aabbccdd").is_ok());
    assert!(validate_hex_color("bg", "#abcd").is_err());
    assert!(validate_theme_id("my_theme-2").is_ok());
    assert!(validate_theme_id("../escape").is_err());
}

#[test]
fn theme_library_loads_saves_updates_and_removes_json_files() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let dir = tmp.path().join("themes");
    assert_eq!(
        ThemeLibrary::load_from_dir(&dir).expect("missing dir"),
        ThemeLibrary::default()
    );

    let ocean = sample_theme("ocean", "Ocean", ThemeAppearance::Dark);
    ocean.save_to_dir(&dir).expect("save ocean");
    let path = dir.join("ocean.json");
    let raw = std::fs::read_to_string(&path).expect("theme json");
    assert_eq!(
        CustomTheme::from_json_str(&raw, &path).expect("parse saved"),
        ocean
    );

    let mut sunset = sample_theme("sunset", "Sunset", ThemeAppearance::Light);
    sunset.colors.bg = "#fedcba".to_owned();
    sunset.save_to_dir(&dir).expect("save sunset");
    std::fs::write(dir.join("notes.txt"), "ignored").expect("write ignored");

    let library = ThemeLibrary::load_from_dir(&dir).expect("load library");
    assert_eq!(library.themes().len(), 2);
    assert_eq!(library.themes()[0].id, "ocean");
    assert_eq!(library.themes()[1].id, "sunset");
    assert_eq!(library.get("sunset").expect("sunset").colors.bg, "#fedcba");

    let mut updated = ocean.clone();
    updated.name = "Aardvark".to_owned();
    let mut library = library;
    library.upsert(updated.clone()).expect("upsert");
    assert_eq!(library.themes()[0].id, "ocean");
    assert_eq!(library.get("ocean").expect("updated"), &updated);
    assert_eq!(library.remove("ocean").expect("removed"), updated);
    assert!(library.get("ocean").is_none());
    assert_eq!(
        theme_file_path(&dir, "ocean").expect("file path"),
        dir.join("ocean.json")
    );
    assert!(theme_file_path(&dir, "../escape").is_err());

    let mut mismatch = sample_theme("actual", "Mismatch", ThemeAppearance::Dark);
    mismatch.id = "actual".to_owned();
    let mismatch_path = dir.join("other.json");
    std::fs::write(&mismatch_path, mismatch.to_json_string().expect("json"))
        .expect("write mismatch");
    let err = ThemeLibrary::load_from_dir(&dir).expect_err("name mismatch must fail");
    assert!(
        err.to_string().contains("does not match file name"),
        "{err}"
    );
}

#[test]
fn config_store_persists_custom_theme_files_and_reloads_them() {
    use crate::{AppPaths, ConfigStore};

    let tmp = tempfile::tempdir().expect("tempdir");
    let paths = AppPaths {
        config_dir: tmp.path().join("config"),
        data_dir: tmp.path().join("data"),
        certs_dir: tmp.path().join("certs"),
        logs_dir: tmp.path().join("logs"),
    };
    let mut store = ConfigStore::open(paths.clone()).expect("open store");
    assert!(store.custom_themes().is_empty());

    let theme = sample_theme("ocean", "Ocean", ThemeAppearance::Dark);
    store.save_custom_theme(theme.clone()).expect("save theme");
    let path = paths.themes_dir().join("ocean.json");
    assert!(path.exists(), "theme JSON should be written");
    let raw = std::fs::read_to_string(&path).expect("read theme");
    assert_eq!(
        CustomTheme::from_json_str(&raw, &path).expect("parse theme"),
        theme
    );

    let reopened = ConfigStore::open(paths.clone()).expect("reopen store");
    assert_eq!(reopened.custom_themes(), std::slice::from_ref(&theme));
    assert_eq!(reopened.custom_theme("ocean"), Some(&theme));

    let mut store = reopened;
    assert!(store.delete_custom_theme("ocean").expect("delete"));
    assert!(!path.exists());
    assert!(store.custom_themes().is_empty());
    let reopened = ConfigStore::open(paths.clone()).expect("reopen empty store");
    assert!(reopened.custom_themes().is_empty());

    std::fs::create_dir_all(paths.themes_dir()).expect("theme dir");
    std::fs::write(paths.themes_dir().join("broken.json"), "{not json").expect("write");
    assert!(ConfigStore::open(paths).is_err());
}
