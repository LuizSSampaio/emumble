use std::path::Path;

use super::library::color_scheme_file_path;
use super::*;

fn sample_variant(bg: &str) -> ThemeVariant {
    let mut colors = ThemeColors::default();
    for &(key, _) in ThemeColors::FIELDS {
        *colors.get_mut(key).expect("field") = "#112233".to_owned();
    }
    colors.bg = bg.to_owned();
    ThemeVariant {
        colors,
        accents: vec!["#ff0000".to_owned(); ACCENT_COUNT],
    }
}

fn sample_scheme(id: &str, name: &str) -> ColorScheme {
    ColorScheme {
        schema_version: CURRENT_COLOR_SCHEME_SCHEMA_VERSION,
        id: id.to_owned(),
        name: name.to_owned(),
        dark: sample_variant("#112233"),
        light: sample_variant("#fedcba"),
    }
}

#[test]
fn bundled_color_schemes_validate_are_unique_and_lookup_by_id() {
    let schemes = builtin_color_schemes();
    assert!(schemes.len() >= 5);
    let ids: std::collections::BTreeSet<&str> = schemes.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids.len(), schemes.len());
    for scheme in schemes {
        scheme.validate().expect("bundled scheme must be valid");
        assert!(is_builtin_color_scheme(&scheme.id));
        assert_eq!(builtin_color_scheme(&scheme.id), Some(scheme));
        assert_ne!(scheme.dark, scheme.light);
    }
    assert!(builtin_color_scheme("catppuccin").is_some());
    assert!(builtin_color_scheme("gruvbox").is_some());
    assert!(!is_builtin_color_scheme("ocean"));
}

#[test]
fn color_scheme_json_roundtrip_contains_dark_and_light_variants() {
    let scheme = sample_scheme("ocean", "Ocean");
    scheme.validate().expect("valid scheme");
    let json = scheme.to_json_string().expect("serialize");
    let parsed = ColorScheme::from_json_str(&json, Path::new("ocean.json")).expect("parse");
    assert_eq!(parsed, scheme);
    assert!(json.contains("\"schema_version\": 2"));
    assert!(json.contains("\"dark\""));
    assert!(json.contains("\"light\""));
    assert!(json.contains("\"bg\": \"#112233\""));
    assert!(json.contains("\"bg\": \"#fedcba\""));
}

#[test]
fn legacy_single_variant_theme_migrates_to_both_variants() {
    let legacy = r##"{
        "schema_version": 1,
        "id": "dusk",
        "name": "Dusk",
        "appearance": "light",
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
        ColorScheme::from_json_str(legacy, Path::new("dusk.json")).expect("migrate legacy");
    assert_eq!(parsed.schema_version, CURRENT_COLOR_SCHEME_SCHEMA_VERSION);
    assert_eq!(parsed.light.colors.text, "#fff");
    assert_eq!(parsed.light.colors.bg, "#000");
    assert_eq!(parsed.dark.colors.bg, "#000");
    assert_eq!(parsed.light.accents.len(), ACCENT_COUNT);
    assert_eq!(parsed.dark.accents.len(), ACCENT_COUNT);

    let unversioned = legacy.replace("\"schema_version\": 1,", "");
    let parsed = ColorScheme::from_json_str(&unversioned, Path::new("dusk.json"))
        .expect("migrate unversioned legacy");
    assert_eq!(parsed.schema_version, CURRENT_COLOR_SCHEME_SCHEMA_VERSION);
    assert_eq!(parsed.dark.colors.text, "#fff");
}

#[test]
fn color_scheme_validation_rejects_invalid_fields_in_either_variant() {
    for bad_id in ["", "Ocean", "-ocean", "ocean/../x", &"a".repeat(49)] {
        let mut scheme = sample_scheme("ocean", "Ocean");
        scheme.id = bad_id.to_owned();
        assert!(scheme.validate().is_err(), "id {bad_id:?} should fail");
    }
    for bad_name in ["", " Ocean", "Ocean ", &"a".repeat(65), "a\nb"] {
        let mut scheme = sample_scheme("ocean", "Ocean");
        scheme.name = bad_name.to_owned();
        assert!(scheme.validate().is_err(), "name {bad_name:?} should fail");
    }
    for bad_color in ["", "112233", "#12", "#12345", "#1234567", "#gggggg"] {
        let mut scheme = sample_scheme("ocean", "Ocean");
        scheme.dark.colors.bg = bad_color.to_owned();
        assert!(
            scheme.validate().is_err(),
            "color {bad_color:?} should fail"
        );
        scheme.dark = sample_variant("#112233");
        scheme.light.colors.bg = bad_color.to_owned();
        assert!(scheme.validate().is_err(), "light color should fail");
    }
    let mut scheme = sample_scheme("ocean", "Ocean");
    scheme.dark.accents.pop();
    assert!(scheme.validate().is_err());
    let mut scheme = sample_scheme("ocean", "Ocean");
    scheme.light.accents[0] = "not-a-color".to_owned();
    assert!(scheme.validate().is_err());
    let mut scheme = sample_scheme("ocean", "Ocean");
    scheme.schema_version = CURRENT_COLOR_SCHEME_SCHEMA_VERSION + 1;
    assert!(scheme.validate().is_err());

    let future = r##"{"schema_version": 99, "id": "x", "name": "X"}"##;
    assert!(ColorScheme::from_json_str(future, Path::new("x.json")).is_err());
    assert!(ColorScheme::from_json_str("{bad json", Path::new("x.json")).is_err());
    assert!(validate_hex_color("bg", "#aabbcc").is_ok());
    assert!(validate_hex_color("bg", "#aabbccdd").is_ok());
    assert!(validate_hex_color("bg", "#abcd").is_err());
    assert!(validate_theme_id("my_theme-2").is_ok());
    assert!(validate_theme_id("../escape").is_err());
}

#[test]
fn color_scheme_library_loads_saves_updates_and_removes_json_files() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let dir = tmp.path().join("themes");
    assert_eq!(
        ColorSchemeLibrary::load_from_dir(&dir).expect("missing dir"),
        ColorSchemeLibrary::default()
    );

    let ocean = sample_scheme("ocean", "Ocean");
    ocean.save_to_dir(&dir).expect("save ocean");
    let path = dir.join("ocean.json");
    let raw = std::fs::read_to_string(&path).expect("scheme json");
    assert_eq!(
        ColorScheme::from_json_str(&raw, &path).expect("parse saved"),
        ocean
    );

    let mut sunset = sample_scheme("sunset", "Sunset");
    sunset.light.colors.bg = "#abcdef".to_owned();
    sunset.save_to_dir(&dir).expect("save sunset");
    std::fs::write(dir.join("notes.txt"), "ignored").expect("write ignored");

    let library = ColorSchemeLibrary::load_from_dir(&dir).expect("load library");
    assert_eq!(library.schemes().len(), 2);
    assert_eq!(library.schemes()[0].id, "ocean");
    assert_eq!(library.schemes()[1].id, "sunset");
    assert_eq!(
        library.get("sunset").expect("sunset").light.colors.bg,
        "#abcdef"
    );

    let mut updated = ocean.clone();
    updated.name = "Aardvark".to_owned();
    let mut library = library;
    library.upsert(updated.clone()).expect("upsert");
    assert_eq!(library.schemes()[0].id, "ocean");
    assert_eq!(library.get("ocean").expect("updated"), &updated);
    assert_eq!(library.remove("ocean").expect("removed"), updated);
    assert!(library.get("ocean").is_none());
    assert_eq!(
        color_scheme_file_path(&dir, "ocean").expect("file path"),
        dir.join("ocean.json")
    );
    assert!(color_scheme_file_path(&dir, "../escape").is_err());

    let mismatch = sample_scheme("actual", "Mismatch");
    let mismatch_path = dir.join("other.json");
    std::fs::write(&mismatch_path, mismatch.to_json_string().expect("json"))
        .expect("write mismatch");
    let err = ColorSchemeLibrary::load_from_dir(&dir).expect_err("name mismatch must fail");
    assert!(
        err.to_string().contains("does not match file name"),
        "{err}"
    );
}

#[test]
fn config_store_persists_color_scheme_files_and_reloads_them() {
    use crate::{AppPaths, ConfigStore};

    let tmp = tempfile::tempdir().expect("tempdir");
    let paths = AppPaths {
        config_dir: tmp.path().join("config"),
        data_dir: tmp.path().join("data"),
        certs_dir: tmp.path().join("certs"),
        logs_dir: tmp.path().join("logs"),
    };
    let mut store = ConfigStore::open(paths.clone()).expect("open store");
    assert!(store.color_schemes().is_empty());

    let scheme = sample_scheme("ocean", "Ocean");
    store
        .save_color_scheme(scheme.clone())
        .expect("save scheme");
    let path = paths.color_schemes_dir().join("ocean.json");
    assert!(path.exists(), "scheme JSON should be written");
    let raw = std::fs::read_to_string(&path).expect("read scheme");
    assert_eq!(
        ColorScheme::from_json_str(&raw, &path).expect("parse scheme"),
        scheme
    );

    let reopened = ConfigStore::open(paths.clone()).expect("reopen store");
    assert_eq!(reopened.color_schemes(), std::slice::from_ref(&scheme));
    assert_eq!(reopened.color_scheme("ocean"), Some(&scheme));

    let mut store = reopened;
    assert!(store.delete_color_scheme("ocean").expect("delete"));
    assert!(!path.exists());
    assert!(store.color_schemes().is_empty());
    let reopened = ConfigStore::open(paths.clone()).expect("reopen empty store");
    assert!(reopened.color_schemes().is_empty());

    std::fs::create_dir_all(paths.color_schemes_dir()).expect("scheme dir");
    std::fs::write(paths.color_schemes_dir().join("broken.json"), "{not json").expect("write");
    assert!(ConfigStore::open(paths).is_err());
}
