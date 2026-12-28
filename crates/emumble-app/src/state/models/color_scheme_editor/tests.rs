use emumble_core::config::{ColorScheme, ThemeVariantKind, builtin_color_scheme};

use super::super::unique_color_scheme_id;
use super::{ColorSchemeEditorState, theme};

#[test]
fn unique_scheme_ids_slugify_deduplicate_and_handle_unicode() {
    assert_eq!(
        unique_color_scheme_id("Ocean Blue", std::iter::empty()),
        "ocean-blue"
    );
    assert_eq!(
        unique_color_scheme_id("Ocean Blue", ["ocean-blue"].into_iter()),
        "ocean-blue-2"
    );
    assert_eq!(
        unique_color_scheme_id("Ocean Blue", ["ocean-blue", "ocean-blue-2"].into_iter()),
        "ocean-blue-3"
    );
    assert_eq!(
        unique_color_scheme_id("!!!", std::iter::empty()),
        "custom-scheme"
    );
    assert_eq!(
        unique_color_scheme_id("Ünïcode", std::iter::empty()),
        "n-code"
    );
}

#[test]
fn editor_builds_validated_scheme_and_syncs_both_variants() {
    let mut editor = ColorSchemeEditorState::new("Dusk");
    editor.sync_all();
    let template = theme::template_color_scheme("dusk", "Dusk");
    assert_eq!(editor.dark.colors.bg, template.dark.colors.bg);
    assert_eq!(editor.light.colors.bg, template.light.colors.bg);
    let built = editor.build_scheme(&[]).expect("template scheme builds");
    assert_eq!(built.id, "dusk");
    assert_eq!(built.name, "Dusk");
    assert_eq!(built.dark.accents.len(), 6);
    assert_eq!(built.light.accents.len(), 6);

    editor.color_bufs[0].edit.text = "#010203".to_owned();
    editor.sync_all();
    assert_eq!(editor.dark.colors.bg, "#010203");
    assert_ne!(editor.light.colors.bg, "#010203");

    assert!(editor.set_variant(ThemeVariantKind::Light));
    editor.color_bufs[0].edit.text = "#fefefe".to_owned();
    editor.sync_all();
    assert_eq!(editor.light.colors.bg, "#fefefe");
    assert!(editor.set_variant(ThemeVariantKind::Dark));
    assert_eq!(editor.color_bufs[0].edit.text, "#010203");

    editor.name = "Ocean".to_owned();
    let existing = vec![ColorScheme {
        id: "ocean".to_owned(),
        ..built.clone()
    }];
    let renamed = editor.build_scheme(&existing).expect("unique id");
    assert_eq!(renamed.id, "ocean-2");
    assert_eq!(renamed.dark.colors.bg, "#010203");
    assert_eq!(renamed.light.colors.bg, "#fefefe");

    let bundled_name = ColorSchemeEditorState::new("Catppuccin")
        .build_scheme(&[])
        .expect("colliding with a bundled scheme gets a suffix");
    assert_eq!(bundled_name.id, "catppuccin-2");

    let mut invalid = ColorSchemeEditorState::from_custom(&built);
    invalid.color_bufs[0].edit.text = "bad".to_owned();
    invalid.sync_all();
    assert!(invalid.build_scheme(&[]).is_err());
    assert_eq!(
        ColorSchemeEditorState::from_custom(&built)
            .original_id
            .as_deref(),
        Some("dusk")
    );
}

#[test]
fn editor_tools_apply_presets_copy_variants_and_reset_single_variant() {
    let mut editor = ColorSchemeEditorState::new("Dusk");
    editor.name = "Keep Me".to_owned();

    let nord = builtin_color_scheme("nord").expect("nord");
    assert!(editor.apply_preset("nord"));
    assert_eq!(editor.dark, nord.dark);
    assert_eq!(editor.light, nord.light);
    assert_eq!(editor.dark.colors.bg, editor.color_bufs[0].edit.text);
    assert_eq!(editor.name, "Keep Me");
    assert!(!editor.apply_preset("not-a-preset"));

    editor.color_bufs[0].edit.text = "#010203".to_owned();
    editor.sync_all();
    assert!(editor.set_variant(ThemeVariantKind::Light));
    assert!(editor.copy_other_variant());
    assert_eq!(editor.light.colors.bg, "#010203");
    assert_eq!(editor.color_bufs[0].edit.text, "#010203");
    assert_eq!(editor.dark.colors.bg, "#010203");

    let template = theme::template_color_scheme("t", "T");
    assert!(editor.reset_variant());
    assert_eq!(editor.light, template.light);
    assert_eq!(editor.color_bufs[0].edit.text, template.light.colors.bg);
    assert_eq!(editor.dark.colors.bg, "#010203");

    assert!(editor.set_variant(ThemeVariantKind::Dark));
    assert!(editor.reset_variant());
    assert_eq!(editor.dark, template.dark);
    assert_eq!(editor.light, template.light);

    let defaults = theme::template_color_scheme("d", "D");
    assert!(!editor.apply_preset("default"));
    assert_eq!(editor.dark, defaults.dark);
    assert_eq!(editor.light, defaults.light);
}
