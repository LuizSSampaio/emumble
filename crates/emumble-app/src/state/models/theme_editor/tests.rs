use emumble_core::config::ThemeAppearance;
use emumble_core::config::{CustomTheme, ThemeChoice, UiTheme};

use super::super::unique_theme_id;
use super::{ThemeEditorState, theme};

#[test]
fn unique_theme_ids_slugify_deduplicate_and_handle_unicode() {
    assert_eq!(
        unique_theme_id("Ocean Blue", std::iter::empty()),
        "ocean-blue"
    );
    assert_eq!(
        unique_theme_id("Ocean Blue", ["ocean-blue"].into_iter()),
        "ocean-blue-2"
    );
    assert_eq!(
        unique_theme_id("Ocean Blue", ["ocean-blue", "ocean-blue-2"].into_iter()),
        "ocean-blue-3"
    );
    assert_eq!(unique_theme_id("!!!", std::iter::empty()), "custom-theme");
    assert_eq!(unique_theme_id("Ünïcode", std::iter::empty()), "n-code");
}

#[test]
fn editor_builds_validated_theme_and_syncs_text_buffers() {
    let mut editor = ThemeEditorState::new("Dusk", ThemeAppearance::Dark);
    editor.sync_all();
    let template = theme::template_theme("dusk", "Dusk", ThemeAppearance::Dark);
    assert_eq!(editor.colors.bg, template.colors.bg);
    let built = editor.build_theme(&[]).expect("template theme builds");
    assert_eq!(built.id, "dusk");
    assert_eq!(built.name, "Dusk");
    assert_eq!(built.accents.len(), 6);

    editor.color_bufs[0].edit.text = "#010203".to_owned();
    editor.sync_all();
    assert_eq!(editor.colors.bg, "#010203");

    editor.name = "Ocean".to_owned();
    let existing = vec![CustomTheme {
        id: "ocean".to_owned(),
        ..built.clone()
    }];
    let renamed = editor.build_theme(&existing).expect("unique id");
    assert_eq!(renamed.id, "ocean-2");

    let mut invalid = ThemeEditorState::from_custom(&built);
    invalid.color_bufs[0].edit.text = "bad".to_owned();
    invalid.sync_all();
    assert!(invalid.build_theme(&[]).is_err());
    assert_eq!(
        ThemeEditorState::from_custom(&built).original_id.as_deref(),
        Some("dusk")
    );
    assert_ne!(
        ThemeChoice::Custom("dusk".to_owned()),
        ThemeChoice::Builtin(UiTheme::Dark)
    );
}
