use emumble_app::state::{AppState, UiAction};
use emumble_core::config::{VdoEncoderPreference, VdoPreset};
use emumble_core::{AppEvent, BackendCommand, CaptureSourceDto, CaptureSourceKindDto};
use rune::tok;

use super::helpers::{click_key, element_keys, shell_runtime};
use super::screen_share_preview::connected_snapshot;

fn click_and_settle(rt: &mut rune::Runtime<AppState>, key: &str) {
    click_key(rt, key);
    rt.frame(1.0);
}

fn element_fill(rt: &rune::Runtime<AppState>, key: &str) -> rune::Color {
    rt.elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"))
        .fill
}

fn element_text(rt: &rune::Runtime<AppState>, key: &str) -> String {
    rt.elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"))
        .text
        .unwrap_or_default()
}

fn seed_monitor(rt: &mut rune::Runtime<AppState>) {
    rt.state
        .dispatch(UiAction::CaptureSourcesLoaded(vec![CaptureSourceDto {
            id: "mon-0".to_owned(),
            title: "Monitor 1".to_owned(),
            kind: CaptureSourceKindDto::Monitor,
            width: 1920,
            height: 1080,
            thumbnail: None,
        }]));
}

#[test]
fn share_picker_highlights_selected_quality_and_applies_chosen_preset() {
    let mut state = AppState::default();
    state.apply_event(AppEvent::ServerSynced(connected_snapshot()));
    let mut rt = shell_runtime(state);
    rt.frame(0.0);

    click_key(&mut rt, "share-screen-button");
    seed_monitor(&mut rt);
    rt.frame(0.0);

    let accent = tok::accent(4, true);
    let unselected = tok::theme(true).control_track;
    assert_eq!(element_fill(&rt, "share-preset-720p30"), accent);
    assert_eq!(element_fill(&rt, "share-preset-1080p60"), unselected);
    assert_eq!(
        element_text(&rt, "share-picker-quality"),
        "Quality: 720p30 · 1280x720 · 30 fps · 2500 kbps"
    );

    click_and_settle(&mut rt, "share-preset-1080p60");
    assert_eq!(element_fill(&rt, "share-preset-720p30"), unselected);
    assert_eq!(element_fill(&rt, "share-preset-1080p60"), accent);
    assert_eq!(
        element_text(&rt, "share-picker-quality"),
        "Quality: 1080p60 · 1920x1080 · 60 fps · 6500 kbps"
    );

    click_and_settle(&mut rt, "share-preset-source");
    assert_eq!(element_fill(&rt, "share-preset-1080p60"), unselected);
    assert_eq!(element_fill(&rt, "share-preset-source"), accent);
    assert_eq!(
        element_text(&rt, "share-picker-quality"),
        "Quality: Source · Native · 60 fps · 6000 kbps"
    );

    click_key(&mut rt, "share-start-button");
    assert!(rt.state.take_pending_commands().iter().any(|cmd| matches!(
        cmd,
        BackendCommand::StartScreenShare(dto) if dto.preset == VdoPreset::Source
    )));
}

#[test]
fn share_picker_custom_quality_adjusts_bitrate_and_remembers_value() {
    let mut state = AppState::default();
    state.apply_event(AppEvent::ServerSynced(connected_snapshot()));
    let mut rt = shell_runtime(state);
    rt.frame(0.0);

    click_key(&mut rt, "share-screen-button");
    seed_monitor(&mut rt);
    rt.frame(0.0);
    assert!(!element_keys(&rt).contains("share-picker-custom-bitrate"));

    click_and_settle(&mut rt, "share-preset-custom");
    assert!(element_keys(&rt).contains("share-picker-custom-bitrate"));
    assert_eq!(
        element_fill(&rt, "share-preset-custom"),
        tok::accent(4, true)
    );
    assert_eq!(element_text(&rt, "share-picker-bitrate-value"), "4000 kbps");

    click_key(&mut rt, "share-picker-bitrate-up");
    click_key(&mut rt, "share-picker-bitrate-up");
    click_key(&mut rt, "share-picker-bitrate-down");
    assert_eq!(
        rt.state.share_picker.preset,
        VdoPreset::Custom { bitrate_kbps: 4500 }
    );
    assert_eq!(element_text(&rt, "share-picker-bitrate-value"), "4500 kbps");
    assert_eq!(
        element_text(&rt, "share-picker-quality"),
        "Quality: Custom · Native · 30 fps · 4500 kbps"
    );

    // Switching away and back preserves the chosen custom bitrate.
    click_and_settle(&mut rt, "share-preset-720p60");
    assert!(!element_keys(&rt).contains("share-picker-custom-bitrate"));
    click_and_settle(&mut rt, "share-preset-custom");
    assert_eq!(
        rt.state.share_picker.preset,
        VdoPreset::Custom { bitrate_kbps: 4500 }
    );
    assert_eq!(element_text(&rt, "share-picker-bitrate-value"), "4500 kbps");

    click_key(&mut rt, "share-start-button");
    assert!(rt.state.take_pending_commands().iter().any(|cmd| matches!(
        cmd,
        BackendCommand::StartScreenShare(dto)
            if dto.preset == VdoPreset::Custom { bitrate_kbps: 4500 }
    )));
}

#[test]
fn share_picker_reflects_saved_bitrate_cap_and_highlights_active_encoder() {
    let mut state = AppState::default();
    state.apply_event(AppEvent::ServerSynced(connected_snapshot()));
    state.settings.vdo.default_preset = VdoPreset::P720_60;
    state.settings.vdo.custom_bitrate_kbps = Some(3_200);
    state.settings.vdo.preferred_encoder = VdoEncoderPreference::Qsv;
    let mut rt = shell_runtime(state);
    rt.frame(0.0);

    click_key(&mut rt, "share-screen-button");
    rt.frame(0.0);
    assert_eq!(
        element_text(&rt, "share-picker-quality"),
        "Quality: 720p60 · 1280x720 · 60 fps · 3200 kbps (cap)"
    );

    click_key(&mut rt, "share-preset-custom");
    assert_eq!(
        rt.state.share_picker.preset,
        VdoPreset::Custom {
            bitrate_kbps: 3_200
        }
    );
    assert_eq!(element_text(&rt, "share-picker-bitrate-value"), "3200 kbps");

    click_key(&mut rt, "share-picker-advanced-toggle");
    let accent = tok::accent(4, true);
    let unselected = tok::theme(true).control_track;
    assert_eq!(element_fill(&rt, "share-encoder-qsv"), accent);
    assert_eq!(element_fill(&rt, "share-encoder-auto"), unselected);
    click_and_settle(&mut rt, "share-encoder-amf");
    assert_eq!(element_fill(&rt, "share-encoder-qsv"), unselected);
    assert_eq!(element_fill(&rt, "share-encoder-amf"), accent);
}
