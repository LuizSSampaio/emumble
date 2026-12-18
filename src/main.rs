use rune::tok::{self, type_};
use rune::{col, text, AppSpec, Cx, El};

#[derive(Default, Clone)]
struct AppState {
    connected: bool,
}

fn view(s: &AppState, _: &mut Cx<AppState>) -> El {
    let t = tok::theme(true);

    let title = text("emumble")
        .font(type_::TITLE)
        .color(t.text);

    let status = text(if s.connected {
        "Connected"
    } else {
        "Disconnected"
    })
    .color(t.text_secondary);

    col()
        .w_full()
        .h_full()
        .center()
        .gap(12.0)
        .fill(t.bg)
        .child(title)
        .child(status)
}

fn main() {
    rune::run(AppSpec::<AppState>::new(
        "emumble",
        (640.0, 480.0),
        AppState::default,
        view,
    ));
}
