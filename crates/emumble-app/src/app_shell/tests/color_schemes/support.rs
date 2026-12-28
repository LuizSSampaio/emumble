use emumble_app::state::AppState;
use emumble_app::state::theme::template_color_scheme;
use emumble_core::config::ColorScheme;
use rune::{Key, KeyEvent, Mods, Runtime};

pub(super) const DT: f64 = 1.0 / 60.0;

pub(super) fn custom_scheme(id: &str, name: &str, dark_bg: &str, light_bg: &str) -> ColorScheme {
    let mut scheme = template_color_scheme(id, name);
    scheme.dark.colors.bg = dark_bg.to_owned();
    scheme.dark.accents[4] = "#a1b2c3".to_owned();
    scheme.light.colors.bg = light_bg.to_owned();
    scheme.light.accents[4] = "#c3b2a1".to_owned();
    scheme.validate().expect("valid color scheme");
    scheme
}

pub(super) fn element_rect(rt: &Runtime<AppState>, key: &str) -> [f32; 4] {
    rt.elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("missing element {key}"))
        .rect
}

pub(super) fn scroll_to_key(rt: &mut Runtime<AppState>, key: &str) {
    for _ in 0..20 {
        let Some(content) = rt
            .elements()
            .into_iter()
            .find(|el| el.key.as_deref() == Some("settings-content"))
        else {
            return;
        };
        let Some(target) = rt
            .elements()
            .into_iter()
            .find(|el| el.key.as_deref() == Some(key))
        else {
            return;
        };
        let [cx, cy, cw, ch] = content.rect;
        let [_, y, _, h] = target.rect;
        let delta = if y + h > cy + ch - 8.0 {
            -(y + h - (cy + ch - 8.0)).max(24.0)
        } else if y < cy + 8.0 {
            (cy + 8.0 - y).max(24.0)
        } else {
            break;
        };
        rt.wheel(cx + cw * 0.5, cy + ch * 0.5, delta);
        rt.frame(DT);
        rt.settle_all();
        rt.frame(0.0);
    }
}

fn type_text(rt: &mut Runtime<AppState>, text: &str) {
    for ch in text.chars() {
        rt.key(KeyEvent::from(Key::Text(ch.to_string())));
        rt.frame(DT);
    }
    rt.frame(0.0);
}

pub(super) fn replace_text(rt: &mut Runtime<AppState>, key: &str, text: &str) {
    scroll_to_key(rt, key);
    rt.click(key);
    rt.frame(DT);
    rt.key(KeyEvent {
        key: Key::Command('a'),
        mods: Mods::CMD,
    });
    rt.frame(DT);
    type_text(rt, text);
}

pub(super) fn open_appearance(rt: &mut Runtime<AppState>) {
    super::super::helpers::open_settings(rt);
    super::super::helpers::click_key(rt, "settings-tab-appearance");
    rt.frame(0.0);
}
