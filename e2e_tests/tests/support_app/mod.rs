#![allow(dead_code)]

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use emumble_app::bridge::{BridgeHandle, UiBridge};
use emumble_app::logging;
use emumble_app::state::AppState;
use emumble_core::config::CURRENT_SCHEMA_VERSION;
use emumble_core::config::audio::{AudioSettings, TransmissionMode};
use emumble_core::config::bookmarks::ServerBookmark;
use emumble_core::config::identity::ClientIdentityMeta;
use emumble_core::config::tofu::TrustedServerCert;
use emumble_core::config::ui::{UiDensity, UiSettings, UiTheme};
use emumble_core::config::vdo::{VdoEncoderPreference, VdoPreset, VdoSettings};
use emumble_core::error::EmumbleError;
use emumble_core::events::{
    AppEvent, BackendCommand, ConnectionPhase, NoticeLevel, TrustedServerCertSummary, UiWaker,
};
use emumble_core::ids::{IdentityId, ServerEndpointKey, ServerId, UserKey, UserOverrideKey};
use emumble_core::paths::{AppPaths, TargetPlatform};
use emumble_core::storage::{
    FileSensitivity, read_optional_bytes, read_optional_string, write_atomic,
};
use emumble_core::store::ConfigStore;
use rune::{AppSpec, Cx, El, Env, Runtime, Tx, Waker as RuneWaker, col, text};
use rustls::crypto::CryptoProvider;
use tempfile::TempDir;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::fmt::MakeWriter;

// ---------------------------------------------------------------------------
// Workspace & Binary Inspection Helpers
// ---------------------------------------------------------------------------

pub fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("e2e_tests/ lives directly under repo root")
        .to_path_buf()
}

pub fn crate_manifest_path(crate_dir_name: &str) -> PathBuf {
    repo_root()
        .join("crates")
        .join(crate_dir_name)
        .join("Cargo.toml")
}

pub fn compiled_emumble_binary() -> Option<PathBuf> {
    let bin_name = if cfg!(windows) {
        "emumble.exe"
    } else {
        "emumble"
    };
    let candidate = repo_root().join("target").join("debug").join(bin_name);
    candidate.is_file().then_some(candidate)
}

pub fn parse_toml_file(path: &Path) -> toml::Value {
    let raw = fs::read_to_string(path)
        .unwrap_or_else(|err| panic!("failed to read {}: {err}", path.display()));
    toml::from_str(&raw)
        .unwrap_or_else(|err| panic!("failed to parse TOML {}: {err}", path.display()))
}

pub fn direct_dependency_names(manifest: &toml::Value) -> Vec<String> {
    let mut names = Vec::new();
    for section in ["dependencies", "dev-dependencies", "build-dependencies"] {
        if let Some(table) = manifest.get(section).and_then(toml::Value::as_table) {
            names.extend(table.keys().cloned());
        }
    }
    names
}

pub fn lockfile_package_names() -> Vec<String> {
    let lock = parse_toml_file(&repo_root().join("Cargo.lock"));
    lock.get("package")
        .and_then(toml::Value::as_array)
        .map(|pkgs| {
            pkgs.iter()
                .filter_map(|p| p.get("name").and_then(toml::Value::as_str))
                .map(ToOwned::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

pub fn active_workspace_dependency_names() -> Vec<String> {
    let manifest_path = repo_root().join("Cargo.toml");
    let output = std::process::Command::new("cargo")
        .args([
            "tree",
            "--manifest-path",
            manifest_path
                .to_str()
                .expect("repo Cargo.toml path must be valid UTF-8"),
            "--workspace",
            "--target",
            "all",
            "--prefix",
            "none",
            "--edges",
            "normal,build,dev",
            "--locked",
        ])
        .output()
        .expect("run cargo tree on workspace");
    assert!(
        output.status.success(),
        "cargo tree failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut names: Vec<String> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .map(ToOwned::to_owned)
        .collect();
    names.sort();
    names.dedup();
    names
}

// ---------------------------------------------------------------------------
// Isolated AppPaths & Env Injection Helpers (Rust 2024 safe: zero env mutation)
// ---------------------------------------------------------------------------

pub fn linux_paths_for_temp(root: &Path) -> Result<AppPaths, EmumbleError> {
    let mut vars: BTreeMap<&str, OsString> = BTreeMap::new();
    vars.insert("HOME", root.join("home").into_os_string());
    vars.insert("XDG_CONFIG_HOME", root.join("xdg_config").into_os_string());
    vars.insert("XDG_DATA_HOME", root.join("xdg_data").into_os_string());
    vars.insert("XDG_STATE_HOME", root.join("xdg_state").into_os_string());
    AppPaths::resolve_for(TargetPlatform::Linux, |k| vars.get(k).cloned())
}

pub fn windows_paths_from_map(vars: &BTreeMap<&str, OsString>) -> Result<AppPaths, EmumbleError> {
    AppPaths::resolve_for(TargetPlatform::Windows, |k| vars.get(k).cloned())
}

pub fn managed_identity_file_path(paths: &AppPaths, id: &IdentityId, ext: &str) -> PathBuf {
    paths.managed_identity_path(id, ext)
}

pub fn normalize_separators(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

// ---------------------------------------------------------------------------
// Tracing Capture & Logging Adapters
// ---------------------------------------------------------------------------

#[derive(Clone, Default)]
pub struct CaptureLogSink {
    buf: Arc<Mutex<Vec<u8>>>,
}

impl CaptureLogSink {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn contents(&self) -> String {
        let guard = self.buf.lock().expect("capture log mutex poisoned");
        String::from_utf8_lossy(&guard).into_owned()
    }
}

pub struct CaptureLogGuard<'a>(MutexGuard<'a, Vec<u8>>);

impl Write for CaptureLogGuard<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for CaptureLogSink {
    type Writer = CaptureLogGuard<'a>;

    fn make_writer(&'a self) -> Self::Writer {
        CaptureLogGuard(self.buf.lock().expect("capture log mutex poisoned"))
    }
}

pub fn with_captured_tracing<F, R>(filter_directive: &str, f: F) -> (R, String)
where
    F: FnOnce() -> R,
{
    let sink = CaptureLogSink::new();
    let filter = EnvFilter::try_new(filter_directive).unwrap_or_else(|_| EnvFilter::new("info"));
    let subscriber = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(sink.clone())
        .with_ansi(false)
        .finish();
    let out = tracing::subscriber::with_default(subscriber, f);
    (out, sink.contents())
}

pub fn parse_env_filter_strict(
    directive: &str,
) -> Result<EnvFilter, tracing_subscriber::filter::ParseError> {
    EnvFilter::try_new(directive)
}

pub fn parse_env_filter_safe_fallback(directive: &str) -> EnvFilter {
    EnvFilter::try_new(directive).unwrap_or_else(|_| EnvFilter::new("info"))
}

pub type LoggingGuardBox = logging::LogGuard;

pub fn init_logging_for_dir(logs_dir: &Path) -> Result<Option<LoggingGuardBox>, EmumbleError> {
    let guard = logging::init_logging(Some(logs_dir));
    Ok(Some(guard))
}

pub fn init_logging_with_directive(
    logs_dir: &Path,
    directive: &str,
) -> Result<Option<LoggingGuardBox>, EmumbleError> {
    let _ = logging::build_env_filter(Some(directive));
    init_logging_for_dir(logs_dir)
}

struct SharedProcessLogging {
    _temp_dir: TempDir,
    logs_dir: PathBuf,
    _guard: Mutex<Option<LoggingGuardBox>>,
}

static SHARED_LOGGING: OnceLock<SharedProcessLogging> = OnceLock::new();

pub fn ensure_shared_process_logging() -> &'static Path {
    let state = SHARED_LOGGING.get_or_init(|| {
        let dir = TempDir::new().expect("create shared log temp dir");
        let logs_dir = dir.path().join("logs");
        fs::create_dir_all(&logs_dir).expect("create shared logs dir");
        let guard = init_logging_for_dir(&logs_dir).ok().flatten();
        SharedProcessLogging {
            _temp_dir: dir,
            logs_dir,
            _guard: Mutex::new(guard),
        }
    });
    &state.logs_dir
}

// ---------------------------------------------------------------------------
// Async-to-UI Bridge & Rune Headless Harness Adapters
// ---------------------------------------------------------------------------

#[derive(Default)]
pub struct CountingWaker {
    count: AtomicUsize,
    lock: Mutex<()>,
    cv: Condvar,
}

impl CountingWaker {
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn count(&self) -> usize {
        self.count.load(Ordering::Acquire)
    }

    pub fn wait_for_at_least(&self, target: usize, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let mut guard = self.lock.lock().expect("waker mutex poisoned");
        while self.count.load(Ordering::Acquire) < target {
            let Some(rem) = deadline.checked_duration_since(Instant::now()) else {
                return false;
            };
            if rem.is_zero() {
                return false;
            }
            let (next_guard, wait_res) = self
                .cv
                .wait_timeout(guard, rem)
                .expect("waker condvar poisoned");
            guard = next_guard;
            if wait_res.timed_out() && self.count.load(Ordering::Acquire) < target {
                return false;
            }
        }
        true
    }
}

impl UiWaker for CountingWaker {
    fn wake(&self) {
        let _guard = self.lock.lock().expect("waker mutex poisoned");
        self.count.fetch_add(1, Ordering::AcqRel);
        self.cv.notify_all();
    }
}

pub struct RuneWakerBridge {
    inner: RuneWaker,
    wakes: Arc<AtomicUsize>,
}

impl RuneWakerBridge {
    pub fn new(inner: RuneWaker, wakes: Arc<AtomicUsize>) -> Arc<Self> {
        Arc::new(Self { inner, wakes })
    }
}

impl UiWaker for RuneWakerBridge {
    fn wake(&self) {
        self.wakes.fetch_add(1, Ordering::AcqRel);
        (self.inner)();
    }
}

pub struct BridgeHarness {
    bridge: UiBridge,
    handle: BridgeHandle,
    state: AppState,
    waker: Arc<CountingWaker>,
}

impl BridgeHarness {
    pub fn start() -> Result<Self, EmumbleError> {
        let waker = CountingWaker::new();
        let waker_trait: Arc<dyn UiWaker> = waker.clone();
        let bridge =
            UiBridge::start(waker_trait).map_err(|err| EmumbleError::Protocol(err.to_string()))?;
        let handle = bridge.handle();
        Ok(Self {
            bridge,
            handle,
            state: AppState::default(),
            waker,
        })
    }

    pub fn handle(&self) -> BridgeHandle {
        self.handle.clone()
    }

    pub fn waker(&self) -> &CountingWaker {
        &self.waker
    }

    pub fn state(&self) -> &AppState {
        &self.state
    }

    pub fn state_mut(&mut self) -> &mut AppState {
        &mut self.state
    }

    pub fn poll_into_state(&mut self) -> bool {
        self.handle.drain_events(&mut self.state)
    }

    pub fn wait_and_poll(&mut self, min_wakes: usize, timeout: Duration) -> bool {
        let woke = self.waker.wait_for_at_least(min_wakes, timeout);
        let changed = self.poll_into_state();
        woke || changed
    }

    pub fn wait_until_state<P>(&mut self, timeout: Duration, mut pred: P) -> bool
    where
        P: FnMut(&AppState) -> bool,
    {
        let deadline = Instant::now() + timeout;
        loop {
            let _ = self.poll_into_state();
            if pred(&self.state) {
                return true;
            }
            if Instant::now() >= deadline {
                return false;
            }
            let current = self.waker.count();
            let rem = deadline
                .saturating_duration_since(Instant::now())
                .min(Duration::from_millis(25));
            let _ = self.waker.wait_for_at_least(current + 1, rem);
        }
    }

    pub fn send(&self, cmd: BackendCommand) -> Result<(), EmumbleError> {
        self.handle
            .send_command(cmd)
            .map_err(|err| EmumbleError::Protocol(err.to_string()))
    }

    pub fn shutdown(mut self) -> Result<(), EmumbleError> {
        self.bridge.shutdown();
        Ok(())
    }
}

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

pub fn make_connect_command(
    endpoint: ServerEndpointKey,
    password: Option<String>,
) -> BackendCommand {
    BackendCommand::Connect {
        bookmark_id: None,
        endpoint,
        username: "e2e_user".to_string(),
        password,
        identity_id: None,
    }
}

pub fn make_tofu_summary(
    sha256_hex: &str,
    subject: &str,
    issuer: &str,
) -> TrustedServerCertSummary {
    TrustedServerCertSummary {
        sha256_hex: sha256_hex.to_string(),
        sha1_hex: None,
        subject: Some(subject.to_string()),
        issuer: Some(issuer.to_string()),
        valid_from: None,
        valid_until: None,
    }
}

// ---------------------------------------------------------------------------
// Domain Service Stub & TLS Crypto Provider Adapters
// ---------------------------------------------------------------------------

pub fn mumble_aws_lc_rs_provider() -> CryptoProvider {
    emumble_mumble::default_crypto_provider()
}

pub fn install_mumble_tls_provider_idempotent() -> Result<(), EmumbleError> {
    emumble_mumble::install_crypto_provider()
}

pub fn exercise_mumble_stub() -> Result<(), EmumbleError> {
    use emumble_mumble::{MumbleClient, StubMumbleClient};
    let client = StubMumbleClient::new();
    assert_eq!(client.phase(), ConnectionPhase::Disconnected);
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| EmumbleError::Protocol(err.to_string()))?;
    rt.block_on(client.disconnect())
}

pub fn exercise_audio_stub() -> Result<(), EmumbleError> {
    use emumble_audio::{AudioDirection, AudioEngine, StubAudioEngine};
    let engine = StubAudioEngine::new();
    let _ = engine.list_devices(AudioDirection::Input)?;
    let _ = engine.meter_snapshot();
    engine.set_self_muted(true)
}

pub fn exercise_media_stub() -> Result<(), EmumbleError> {
    use emumble_media::{ScreenCaptureProvider, StubMediaPipeline};
    let pipeline = StubMediaPipeline::new();
    let _ = pipeline.list_sources()?;
    pipeline.start_capture("display-0")
}

pub fn exercise_vdo_stub() -> Result<(), EmumbleError> {
    use emumble_vdo::{StubVdoCoordinator, VdoCoordinator};
    let coord = StubVdoCoordinator::new();
    assert!(coord.metrics("stream-1").is_none());
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| EmumbleError::Vdo(err.to_string()))?;
    rt.block_on(coord.stop_publish("stream-1".to_string()))
}

pub fn exercise_all_domain_stubs_concurrent(threads: usize) -> Vec<Result<(), EmumbleError>> {
    use emumble_audio::{AudioEngine, StubAudioEngine};
    use emumble_media::{LoopbackCaptureProvider, ScreenCaptureProvider, StubMediaPipeline};
    use emumble_mumble::{MumbleClient, StubMumbleClient};
    use emumble_vdo::{StubVdoCoordinator, VdoCoordinator};

    fn assert_send_sync<T: Send + Sync + ?Sized>() {}
    assert_send_sync::<StubMumbleClient>();
    assert_send_sync::<StubAudioEngine>();
    assert_send_sync::<StubMediaPipeline>();
    assert_send_sync::<StubVdoCoordinator>();
    assert_send_sync::<dyn MumbleClient>();
    assert_send_sync::<dyn AudioEngine>();
    assert_send_sync::<dyn ScreenCaptureProvider>();
    assert_send_sync::<dyn LoopbackCaptureProvider>();
    assert_send_sync::<dyn VdoCoordinator>();

    let mumble = Arc::new(StubMumbleClient::new());
    let audio = Arc::new(StubAudioEngine::new());
    let media = Arc::new(StubMediaPipeline::new());
    let vdo = Arc::new(StubVdoCoordinator::new());

    std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(threads);
        for _ in 0..threads {
            let m = Arc::clone(&mumble);
            let a = Arc::clone(&audio);
            let md = Arc::clone(&media);
            let v = Arc::clone(&vdo);
            handles.push(scope.spawn(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("build thread-local tokio runtime");
                let r_m = rt.block_on(m.disconnect());
                let r_a = a.set_self_muted(true);
                let r_md = md.start_capture("display-0");
                let r_v = rt.block_on(v.stop_publish("stream-1".to_string()));
                vec![r_m, r_a, r_md, r_v]
            }));
        }
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("domain worker thread panicked"))
            .collect()
    })
}

// ---------------------------------------------------------------------------
// ConfigStore & Domain Config Model Adapters
// ---------------------------------------------------------------------------

fn current_unix_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock after UNIX epoch")
        .as_secs() as i64
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TofuLookupOutcome {
    Unknown,
    Matched,
    Mismatch { expected_sha256: String },
}

pub fn open_store(paths: AppPaths) -> Result<ConfigStore, EmumbleError> {
    ConfigStore::open(paths)
}

pub fn schema_version_const() -> u32 {
    CURRENT_SCHEMA_VERSION
}

pub fn new_bookmark(
    label: &str,
    host: &str,
    port: u16,
    username: &str,
    password: Option<&str>,
    access_tokens: Vec<String>,
    identity_id: Option<IdentityId>,
) -> ServerBookmark {
    ServerBookmark {
        id: ServerId::new_v4(),
        label: label.to_string(),
        host: host.to_string(),
        port,
        username: username.to_string(),
        password: password.map(ToOwned::to_owned),
        access_tokens,
        identity_id,
        auto_connect: false,
        last_channel: None,
    }
}

pub fn bookmark_id(b: &ServerBookmark) -> ServerId {
    b.id.clone()
}

pub fn store_add_bookmark(
    store: &mut ConfigStore,
    bookmark: ServerBookmark,
) -> Result<(), EmumbleError> {
    store.add_bookmark(bookmark)?;
    store.save_bookmarks()
}

pub fn store_update_bookmark(
    store: &mut ConfigStore,
    bookmark: ServerBookmark,
) -> Result<(), EmumbleError> {
    store.update_bookmark(bookmark)?;
    store.save_bookmarks()
}

pub fn store_reorder_bookmarks(
    store: &mut ConfigStore,
    order: &[ServerId],
) -> Result<(), EmumbleError> {
    store.reorder_bookmarks(order)?;
    store.save_bookmarks()
}

pub fn store_remove_bookmark(store: &mut ConfigStore, id: &ServerId) -> Result<(), EmumbleError> {
    store.remove_bookmark(id)?;
    store.save_bookmarks()
}

pub fn store_bookmarks(store: &ConfigStore) -> Vec<ServerBookmark> {
    store.bookmarks().to_vec()
}

pub fn new_trusted_cert(
    sha256_hex: &str,
    sha1_hex: Option<&str>,
    subject: Option<&str>,
    issuer: Option<&str>,
) -> TrustedServerCert {
    TrustedServerCert::new(
        sha256_hex,
        sha1_hex,
        subject.map(ToOwned::to_owned),
        issuer.map(ToOwned::to_owned),
        Some("2026-01-01T00:00:00Z".to_string()),
        Some("2027-01-01T00:00:00Z".to_string()),
        1_700_000_000,
    )
    .expect("valid trusted server cert")
}

pub fn store_lookup_tofu(
    store: &mut ConfigStore,
    endpoint: &ServerEndpointKey,
    presented_sha256_hex: &str,
) -> Result<TofuLookupOutcome, EmumbleError> {
    use emumble_core::config::tofu::TofuLookup;
    match store.verify_trusted_cert(endpoint, presented_sha256_hex)? {
        TofuLookup::Unknown => Ok(TofuLookupOutcome::Unknown),
        TofuLookup::Matched(_) => Ok(TofuLookupOutcome::Matched),
        TofuLookup::Mismatch { expected, .. } => Ok(TofuLookupOutcome::Mismatch {
            expected_sha256: expected.sha256_hex,
        }),
    }
}

pub fn store_trust_cert(
    store: &mut ConfigStore,
    endpoint: ServerEndpointKey,
    cert: TrustedServerCert,
) -> Result<(), EmumbleError> {
    store.trust_server_cert(endpoint, cert)?;
    store.save_trusted_certs()
}

pub fn store_replace_trusted_cert(
    store: &mut ConfigStore,
    endpoint: ServerEndpointKey,
    cert: TrustedServerCert,
) -> Result<(), EmumbleError> {
    store.replace_trusted_cert(endpoint, cert)?;
    store.save_trusted_certs()
}

pub fn store_trusted_cert_timestamps(
    store: &ConfigStore,
    endpoint: &ServerEndpointKey,
) -> Option<(i64, i64)> {
    store
        .trusted_cert(endpoint)
        .map(|cert| (cert.first_seen_unix, cert.last_seen_unix))
}

pub fn make_identity_id(raw: &str) -> Result<IdentityId, EmumbleError> {
    IdentityId::parse(raw)
}

pub fn store_create_managed_identity(
    store: &mut ConfigStore,
    id: IdentityId,
    label: &str,
    ext: &str,
    bytes: &[u8],
) -> Result<ClientIdentityMeta, EmumbleError> {
    use emumble_core::config::identity::{IdentityFormat, IdentityImportRequest, IdentityMaterial};
    let format = match ext.trim_start_matches('.').to_ascii_lowercase().as_str() {
        "pem" => IdentityFormat::Pem,
        "p12" | "pfx" | "pkcs12" => IdentityFormat::Pkcs12,
        other => {
            return Err(EmumbleError::validation(format!(
                "unsupported identity format extension '{other}'"
            )));
        }
    };
    let material = IdentityMaterial::new(bytes.to_vec(), None)?;
    store.import_identity(IdentityImportRequest {
        id,
        label: label.to_string(),
        common_name: None,
        format,
        material,
        created_at_unix: current_unix_secs(),
    })
}

pub fn store_read_identity_bytes(
    store: &ConfigStore,
    id: &IdentityId,
) -> Result<Vec<u8>, EmumbleError> {
    store.read_identity_bytes(id)
}

pub fn store_list_identities(store: &ConfigStore) -> Vec<ClientIdentityMeta> {
    store.identities().to_vec()
}

pub fn store_audio_settings(store: &ConfigStore) -> AudioSettings {
    store.audio_settings().clone()
}

pub fn store_save_audio_settings(
    store: &mut ConfigStore,
    settings: AudioSettings,
) -> Result<(), EmumbleError> {
    store.set_audio_settings(settings)?;
    store.save_config()
}

pub fn configure_ptt_audio(
    settings: &mut AudioSettings,
    shortcut: &str,
    release_delay_ms: u32,
    aec: bool,
    ns: bool,
    agc: bool,
    master_gain: f32,
    opus_frame_ms: u16,
    opus_bitrate_bps: u32,
) {
    settings.transmission_mode = TransmissionMode::PushToTalk;
    settings.ptt_shortcut = Some(shortcut.to_string());
    settings.ptt_release_delay_ms = release_delay_ms;
    settings.aec_enabled = aec;
    settings.noise_suppression_enabled = ns;
    settings.agc_enabled = agc;
    settings.master_output_gain = master_gain;
    settings.opus_frame_ms = opus_frame_ms;
    settings.opus_bitrate_bps = opus_bitrate_bps;
}

pub fn make_user_override_key(server_id: ServerId, user: UserKey) -> UserOverrideKey {
    UserOverrideKey { server_id, user }
}

pub fn store_set_user_override(
    store: &mut ConfigStore,
    key: UserOverrideKey,
    volume: f32,
    muted: bool,
) -> Result<(), EmumbleError> {
    store.set_user_override_values(key, volume, muted)?;
    store.save_user_overrides()
}

pub fn store_get_user_override(store: &ConfigStore, key: &UserOverrideKey) -> (f32, bool) {
    store.effective_user_override(key)
}

pub fn store_remove_user_override(
    store: &mut ConfigStore,
    key: &UserOverrideKey,
) -> Result<(), EmumbleError> {
    store
        .remove_user_override(key)
        .ok_or_else(|| EmumbleError::not_found(format!("user override '{key}'")))?;
    store.save_user_overrides()
}

pub fn store_vdo_settings(store: &ConfigStore) -> VdoSettings {
    store.vdo_settings().clone()
}

pub fn store_save_vdo_settings(
    store: &mut ConfigStore,
    settings: VdoSettings,
) -> Result<(), EmumbleError> {
    store.set_vdo_settings(settings)?;
    store.save_config()
}

pub fn store_ui_settings(store: &ConfigStore) -> UiSettings {
    store.ui_settings().clone()
}

pub fn store_save_ui_settings(
    store: &mut ConfigStore,
    settings: UiSettings,
) -> Result<(), EmumbleError> {
    store.set_ui_settings(settings)?;
    store.save_config()
}

pub fn new_vdo_default() -> VdoSettings {
    VdoSettings::default()
}

pub fn new_ui_default() -> UiSettings {
    UiSettings::default()
}

pub fn bookmark_identity_id(b: &ServerBookmark) -> Option<&IdentityId> {
    b.identity_id.as_ref()
}

pub fn bookmark_label(b: &ServerBookmark) -> &str {
    &b.label
}

pub fn bookmark_host(b: &ServerBookmark) -> &str {
    &b.host
}

pub fn bookmark_set_label_and_host(b: &mut ServerBookmark, label: &str, host: &str) {
    b.label = label.to_string();
    b.host = host.to_string();
}

pub fn configure_vad_audio(settings: &mut AudioSettings, vad_hold_ms: u32, master_gain: f32) {
    settings.transmission_mode = TransmissionMode::Vad;
    settings.vad_hold_ms = vad_hold_ms;
    settings.master_output_gain = master_gain;
}

pub fn assert_ptt_audio_matches(
    settings: &AudioSettings,
    expected_shortcut: &str,
    expected_release_delay_ms: u32,
    expected_gain: f32,
    expected_opus_frame_ms: u16,
    expected_opus_bitrate_bps: u32,
) {
    assert_eq!(settings.transmission_mode, TransmissionMode::PushToTalk);
    assert_eq!(settings.ptt_shortcut.as_deref(), Some(expected_shortcut));
    assert_eq!(settings.ptt_release_delay_ms, expected_release_delay_ms);
    assert!(settings.aec_enabled);
    assert!(settings.noise_suppression_enabled);
    assert!(settings.agc_enabled);
    assert!((settings.master_output_gain - expected_gain).abs() < 1e-5);
    assert_eq!(settings.opus_frame_ms, expected_opus_frame_ms);
    assert_eq!(settings.opus_bitrate_bps, expected_opus_bitrate_bps);
}

pub fn assert_vad_audio_matches(
    settings: &AudioSettings,
    expected_vad_hold_ms: u32,
    expected_gain: f32,
) {
    assert_eq!(settings.transmission_mode, TransmissionMode::Vad);
    assert_eq!(settings.vad_hold_ms, expected_vad_hold_ms);
    assert!((settings.master_output_gain - expected_gain).abs() < 1e-5);
}

pub fn audio_master_gain(settings: &AudioSettings) -> f32 {
    settings.master_output_gain
}

pub fn vdo_signaling_url(settings: &VdoSettings) -> &str {
    &settings.signaling_url
}

pub fn vdo_set_signaling_url(settings: &mut VdoSettings, url: &str) {
    settings.signaling_url = url.to_string();
}

pub fn assert_custom_vdo_and_ui_persisted(
    reloaded_vdo: &VdoSettings,
    expected_vdo: &VdoSettings,
    reloaded_ui: &UiSettings,
    expected_ui: &UiSettings,
) {
    assert_eq!(reloaded_vdo.signaling_url, expected_vdo.signaling_url);
    assert_eq!(
        reloaded_vdo.include_system_audio,
        expected_vdo.include_system_audio
    );
    assert_eq!(reloaded_vdo.default_preset, expected_vdo.default_preset);
    assert_eq!(
        reloaded_vdo.preferred_encoder,
        expected_vdo.preferred_encoder
    );
    assert_eq!(reloaded_ui.theme, expected_ui.theme);
    assert_eq!(reloaded_ui.density, expected_ui.density);
    assert_eq!(
        reloaded_ui.minimize_to_tray_on_close,
        expected_ui.minimize_to_tray_on_close
    );
    assert_eq!(reloaded_ui.mute_shortcut, expected_ui.mute_shortcut);
    assert_eq!(reloaded_ui.deafen_shortcut, expected_ui.deafen_shortcut);
}

pub fn configure_custom_vdo_and_ui(
    vdo: &mut VdoSettings,
    ui: &mut UiSettings,
    signaling_url: &str,
    turn_credential: &str,
) {
    vdo.signaling_url = signaling_url.to_string();
    vdo.stun_servers = vec!["stun:stun.l.google.com:19302".to_string()];
    vdo.turn_servers = vec![emumble_core::config::vdo::TurnServerConfig {
        url: "turn:turn.example.org:3478".to_string(),
        username: Some("emumble_turn".to_string()),
        credential: Some(turn_credential.to_string()),
    }];
    vdo.default_preset = VdoPreset::P1080_60;
    vdo.preferred_encoder = VdoEncoderPreference::Vaapi;
    vdo.include_system_audio = true;

    ui.theme = UiTheme::Dark;
    ui.density = UiDensity::Compact;
    ui.minimize_to_tray_on_close = true;
    ui.mute_shortcut = Some("Ctrl+Shift+M".to_string());
    ui.deafen_shortcut = Some("Ctrl+Shift+D".to_string());
}

/// Dynamically inspect a persisted `config_file()` (TOML or JSON) and write a
/// `schema_version = 0` legacy variant stripping optional newer fields so
/// migration tests remain format-agnostic (anti-brittleness rule #1).
pub fn downgrade_config_file_to_v0_missing_new_sections(config_path: &Path) {
    let raw = read_optional_string(config_path)
        .expect("read config file")
        .expect("config file must exist before downgrade");
    let is_json = config_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("json"))
        || raw.trim_start().starts_with('{');

    let updated = if is_json {
        let mut doc: serde_json::Value =
            serde_json::from_str(&raw).expect("parse existing JSON config");
        if let Some(obj) = doc.as_object_mut() {
            obj.insert("schema_version".to_string(), serde_json::json!(0));
            obj.remove("vdo");
            obj.remove("ui");
            if let Some(audio) = obj.get_mut("audio").and_then(|v| v.as_object_mut()) {
                audio.remove("opus_bitrate_bps");
                audio.remove("opus_frame_ms");
            }
        }
        serde_json::to_string_pretty(&doc).expect("serialize v0 JSON config")
    } else {
        let mut doc: toml::Value = toml::from_str(&raw).expect("parse existing TOML config");
        if let Some(table) = doc.as_table_mut() {
            table.insert("schema_version".to_string(), toml::Value::Integer(0));
            table.remove("vdo");
            table.remove("ui");
            if let Some(audio) = table.get_mut("audio").and_then(toml::Value::as_table_mut) {
                audio.remove("opus_bitrate_bps");
                audio.remove("opus_frame_ms");
            }
        }
        toml::to_string_pretty(&doc).expect("serialize v0 TOML config")
    };

    write_atomic(config_path, updated.as_bytes(), FileSensitivity::Standard)
        .expect("write v0 config atomically");
}

pub fn count_stray_temp_files(dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| {
            let name = entry.file_name();
            let s = name.to_string_lossy();
            s.contains(".tmp") || s.starts_with(".tmp")
        })
        .count()
}

pub fn read_raw_bytes(path: &Path) -> Result<Option<Vec<u8>>, EmumbleError> {
    read_optional_bytes(path)
}

pub fn write_raw_atomic(
    path: &Path,
    bytes: &[u8],
    sensitivity: FileSensitivity,
) -> Result<(), EmumbleError> {
    write_atomic(path, bytes, sensitivity)
}

pub fn sample_notice_levels() -> [NoticeLevel; 3] {
    [NoticeLevel::Info, NoticeLevel::Warning, NoticeLevel::Error]
}
