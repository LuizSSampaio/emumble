use std::sync::Arc;
use std::sync::atomic::AtomicUsize;

use emumble_app::bridge::{BridgeHandle, UiBridge};
use emumble_app::state::AppState;
use emumble_core::events::{AppEvent, ConnectionPhase, UiWaker};
use rune::{AppSpec, Cx, El, Env, Runtime, Tx, Waker as RuneWaker, col, text};

use super::bridge::RuneWakerBridge;

// ---------------------------------------------------------------------------
// Rune Headless Harness & AppState Adapters
// ---------------------------------------------------------------------------

pub struct HeadlessRuneBridgeState {
    pub app_state: AppState,
    pub bridge: Option<UiBridge>,
    pub handle: Option<BridgeHandle>,
    pub setup_wakes: Arc<AtomicUsize>,
    pub poll_calls: usize,
    pub saw_backend_ready: bool,
}

impl Default for HeadlessRuneBridgeState {
    fn default() -> Self {
        Self {
            app_state: AppState::default(),
            bridge: None,
            handle: None,
            setup_wakes: Arc::new(AtomicUsize::new(0)),
            poll_calls: 0,
            saw_backend_ready: false,
        }
    }
}

fn rune_view(state: &HeadlessRuneBridgeState, _: &mut Cx<HeadlessRuneBridgeState>) -> El {
    let phase_label = format!("phase:{:?}", app_state_phase(&state.app_state));
    col().child(text("emumble")).child(text(phase_label))
}

fn rune_setup(state: &mut HeadlessRuneBridgeState, waker: RuneWaker) {
    let adapter: Arc<dyn UiWaker> = RuneWakerBridge::new(waker, Arc::clone(&state.setup_wakes));
    let bridge = UiBridge::start(adapter).expect("start UiBridge from Rune setup");
    state.handle = Some(bridge.handle());
    state.bridge = Some(bridge);
}

fn rune_poll(state: &mut HeadlessRuneBridgeState, _clock: f64, _tx: &mut Tx) -> bool {
    state.poll_calls += 1;
    let Some(handle) = state.handle.as_ref() else {
        return false;
    };
    let changed = handle.drain_events(&mut state.app_state);
    if app_state_backend_ready(&state.app_state) {
        state.saw_backend_ready = true;
    }
    changed
}

pub fn build_headless_rune_app_runtime() -> Runtime<HeadlessRuneBridgeState> {
    let mut spec = AppSpec::without_init("emumble-e2e", (640.0, 480.0), rune_view);
    spec.setup = Some(rune_setup);
    spec.poll = Some(rune_poll);
    spec.with_init(HeadlessRuneBridgeState::default)
        .headless_runtime((640.0, 480.0), Env::default())
}

pub fn app_state_phase(state: &AppState) -> ConnectionPhase {
    state.connection_phase
}

pub fn app_state_backend_ready(state: &AppState) -> bool {
    state.backend_ready
}

pub fn app_state_notifications_len(state: &AppState) -> usize {
    state.notifications.len()
}

pub fn app_state_apply_event(state: &mut AppState, event: AppEvent) -> bool {
    state.apply_event(event)
}
