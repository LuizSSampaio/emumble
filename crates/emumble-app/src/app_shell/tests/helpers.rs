use emumble_app::state::AppState;
use emumble_core::{AudioDeviceDirectionDto, AudioDeviceDto};
use rune::{Env, Runtime};

pub(super) fn shell_runtime(state: AppState) -> Runtime<AppState> {
    let spec = crate::shell_app_spec();
    Runtime::new(state, spec.view, (1120.0, 720.0), Env::new(true, 1.0))
}

pub(super) fn element_keys(rt: &Runtime<AppState>) -> std::collections::BTreeSet<String> {
    rt.elements().into_iter().filter_map(|el| el.key).collect()
}

pub(super) fn click_key(rt: &mut Runtime<AppState>, key: &str) {
    rt.click(key);
    rt.frame(0.0);
}

pub(super) fn scroll_settings(rt: &mut Runtime<AppState>, dy: f32) {
    let content = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("settings-content"))
        .expect("settings content");
    let [x, y, width, height] = content.rect;
    rt.wheel(x + width * 0.5, y + height * 0.5, dy);
    rt.frame(0.016);
    rt.settle_all();
    rt.frame(0.0);
}

pub(super) fn open_settings(rt: &mut Runtime<AppState>) {
    rt.frame(0.0);
    click_key(rt, "settings-button");
    assert!(rt.state.settings_panel.open, "settings popup should open");
}

pub(super) fn sample_device(id: &str, direction: AudioDeviceDirectionDto) -> AudioDeviceDto {
    AudioDeviceDto {
        id: id.to_owned(),
        name: format!("Device {id}"),
        direction,
        is_default: false,
        sample_rate_hz: 48_000,
        channels: 2,
    }
}
