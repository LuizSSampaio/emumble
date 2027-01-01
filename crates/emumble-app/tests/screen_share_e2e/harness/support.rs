use std::cell::RefCell;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use emumble_app::services::init_tls_provider;
use emumble_app::state::{AppState, VideoFramePresenter, render_with_frames};
use emumble_core::{MumbleChannel, MumbleServerConfig, MumbleServerSnapshot, MumbleUser, UiWaker};
use emumble_vdo::VdoSignalingConfig;
use emumble_vdo::signal_server::SignalServer;
use rune::Cx;

pub(crate) const WAIT_TIMEOUT: Duration = Duration::from_secs(10);
pub(crate) const CHANNEL_ID: u32 = 10;

thread_local! {
    pub(super) static TEST_PRESENTER: RefCell<Option<VideoFramePresenter>> =
        const { RefCell::new(None) };
}

pub(super) fn test_view(ui: &AppState, _cx: &mut Cx<AppState>) -> rune::El {
    TEST_PRESENTER.with(|cell| {
        let guard = cell.borrow();
        render_with_frames(ui, guard.as_ref())
    })
}

#[derive(Default)]
pub(crate) struct CountingWaker(AtomicUsize);

impl UiWaker for CountingWaker {
    fn wake(&self) {
        self.0.fetch_add(1, Ordering::Release);
    }
}

pub(crate) fn wait_until(timeout: Duration, mut pred: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if pred() {
            return true;
        }
        thread::sleep(Duration::from_millis(10));
    }
    pred()
}

pub(crate) fn start_strict_server() -> (tokio::runtime::Runtime, SignalServer, VdoSignalingConfig) {
    let _ = init_tls_provider();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("build test tokio runtime");
    let (server, url) = rt.block_on(async {
        let srv = SignalServer::bind_strict("127.0.0.1:0")
            .await
            .expect("bind strict signal server");
        let url = srv.url();
        (srv, url)
    });
    let sig_cfg = VdoSignalingConfig {
        signaling_url: url,
        ice_servers: Vec::new(),
        connect_timeout_ms: 5_000,
    };
    (rt, server, sig_cfg)
}

fn make_user(session: u32, name: &str, channel_id: u32) -> MumbleUser {
    MumbleUser {
        session,
        user_id: Some(session),
        name: name.to_owned(),
        channel_id,
        self_mute: false,
        self_deaf: false,
        mute: false,
        deaf: false,
        suppress: false,
        priority_speaker: false,
        recording: false,
        comment_html: None,
        comment_spans: Vec::new(),
        cert_hash: None,
    }
}

pub(super) fn make_snapshot(
    own_session: u32,
    channel_id: u32,
    allow_html: bool,
) -> MumbleServerSnapshot {
    MumbleServerSnapshot {
        own_session,
        channels: vec![MumbleChannel {
            id: channel_id,
            parent_id: Some(0),
            name: "ScreenRoom".to_owned(),
            description_html: None,
            description_spans: Vec::new(),
            links: Vec::new(),
            temporary: false,
            position: 0,
            max_users: 0,
            is_enter_restricted: false,
            can_enter: true,
        }],
        users: vec![
            make_user(1, "alice", channel_id),
            make_user(2, "bob", channel_id),
        ],
        config: MumbleServerConfig {
            allow_html,
            message_length: Some(5000),
            ..MumbleServerConfig::default()
        },
        permissions: Vec::new(),
    }
}

pub(super) fn new_waker() -> Arc<CountingWaker> {
    Arc::new(CountingWaker::default())
}
