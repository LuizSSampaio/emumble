use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use emumble_app::bridge::{BridgeConfig, LiveBackendHandler, UiBridge};
use emumble_app::services::{LiveServices, NoopShortcutHost, init_tls_provider};
use emumble_app::state::AppState;
use emumble_app::updater::{HttpResponse, UpdateError, UpdateHttp, UpdatePlatform, UpdateService};
use emumble_audio::MockAudioHal;
use emumble_core::{BackendCommand, UpdatePhaseDto};
use emumble_mumble::LiveMumbleConfig;

use crate::helpers::{CountingWaker, TEST_WAIT_TIMEOUT, TempDirGuard, wait_until};

const API_URL: &str = "https://api.example.test/releases/latest";

struct MockHttp {
    routes: HashMap<String, Result<HttpResponse, UpdateError>>,
    requested: Mutex<Vec<String>>,
}

impl UpdateHttp for MockHttp {
    fn get(
        &self,
        url: String,
        _max_bytes: usize,
    ) -> Pin<Box<dyn Future<Output = Result<HttpResponse, UpdateError>> + Send + 'static>> {
        self.requested.lock().expect("lock").push(url.clone());
        let response = self
            .routes
            .get(&url)
            .cloned()
            .unwrap_or_else(|| Err(UpdateError::Http(format!("unexpected {url}"))));
        Box::pin(async move { response })
    }
}

fn platform() -> UpdatePlatform {
    if cfg!(target_os = "windows") {
        UpdatePlatform::Windows
    } else {
        UpdatePlatform::Linux
    }
}

fn asset_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "emumble-windows-x64.exe"
    } else {
        "emumble-linux-x64"
    }
}

fn release_json(tag: &str, asset_url: &str) -> String {
    format!(
        r#"{{"tag_name":"{tag}","html_url":"https://github.com/LuizSSampaio/emumble/releases/tag/{tag}","assets":[{{"name":"{}","browser_download_url":"{asset_url}"}}]}}"#,
        asset_name()
    )
}

fn start_bridge(
    target: &std::path::Path,
    routes: HashMap<String, Result<HttpResponse, UpdateError>>,
) -> (UiBridge, AppState, Arc<MockHttp>) {
    let _ = init_tls_provider();
    let mock = Arc::new(MockHttp {
        routes,
        requested: Mutex::new(Vec::new()),
    });
    let http: Arc<dyn UpdateHttp> = mock.clone();
    let updater = Arc::new(UpdateService::new(
        "0.1.0",
        platform(),
        target,
        http,
        API_URL,
    ));
    let waker = Arc::new(CountingWaker::default());
    let services = LiveServices::in_memory_with_audio(
        waker.clone(),
        LiveMumbleConfig::default(),
        Some(Arc::new(MockAudioHal::new())),
        Arc::new(NoopShortcutHost),
    )
    .expect("services")
    .with_updater(updater);
    let bridge = UiBridge::start_with_handler(
        waker,
        BridgeConfig::default(),
        LiveBackendHandler::with_services(services),
    )
    .expect("bridge");
    (bridge, AppState::default(), mock)
}

#[test]
fn manual_check_reports_available_then_installs_update() {
    let temp = TempDirGuard::new("emumble-update-manual");
    let target = temp.path().join("emumble");
    std::fs::write(&target, b"old-binary").expect("old");
    let asset_url = "https://downloads.example.test/emumble";
    let mut routes = HashMap::new();
    routes.insert(
        API_URL.to_owned(),
        Ok(HttpResponse {
            status: 200,
            headers: Vec::new(),
            body: release_json("v0.2.0", asset_url).into_bytes(),
        }),
    );
    routes.insert(
        asset_url.to_owned(),
        Ok(HttpResponse {
            status: 200,
            headers: Vec::new(),
            body: b"new-binary".to_vec(),
        }),
    );
    let (mut bridge, mut ui, mock) = start_bridge(&target, routes);
    let handle = bridge.handle();
    handle
        .send_command(BackendCommand::CheckForUpdates {
            auto_install: false,
        })
        .expect("check");

    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.update_status.phase == UpdatePhaseDto::Available
    }));
    assert_eq!(ui.update_status.latest_version.as_deref(), Some("0.2.0"));
    assert_eq!(ui.update_status.asset_name.as_deref(), Some(asset_name()));
    assert_eq!(std::fs::read(&target).expect("read old"), b"old-binary");

    handle
        .send_command(BackendCommand::InstallUpdate)
        .expect("install");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.update_status.phase == UpdatePhaseDto::Installed
    }));
    assert_eq!(std::fs::read(&target).expect("read new"), b"new-binary");
    assert_eq!(ui.update_status.latest_version.as_deref(), Some("0.2.0"));
    assert!(
        ui.notifications
            .iter()
            .any(|(_, message)| message.contains("Updated to emumble 0.2.0"))
    );
    assert_eq!(
        mock.requested.lock().expect("lock").as_slice(),
        &[API_URL.to_owned(), API_URL.to_owned(), asset_url.to_owned()]
    );
    bridge.shutdown();
}

#[test]
fn auto_install_check_downloads_and_replaces_executable() {
    let temp = TempDirGuard::new("emumble-update-auto");
    let target = temp.path().join(if cfg!(target_os = "windows") {
        "emumble.exe"
    } else {
        "emumble"
    });
    std::fs::write(&target, b"old-auto").expect("old");
    let asset_url = "https://downloads.example.test/emumble-auto";
    let mut routes = HashMap::new();
    routes.insert(
        API_URL.to_owned(),
        Ok(HttpResponse {
            status: 200,
            headers: Vec::new(),
            body: release_json("v0.3.0", asset_url).into_bytes(),
        }),
    );
    routes.insert(
        asset_url.to_owned(),
        Ok(HttpResponse {
            status: 200,
            headers: Vec::new(),
            body: b"new-auto".to_vec(),
        }),
    );
    let (mut bridge, mut ui, _mock) = start_bridge(&target, routes);
    let handle = bridge.handle();
    handle
        .send_command(BackendCommand::CheckForUpdates { auto_install: true })
        .expect("auto check");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.update_status.phase == UpdatePhaseDto::Installed
    }));
    assert_eq!(ui.update_status.latest_version.as_deref(), Some("0.3.0"));
    assert_eq!(std::fs::read(&target).expect("read"), b"new-auto");
    bridge.shutdown();
}

#[test]
fn check_reports_up_to_date_and_failures_without_touching_executable() {
    let temp = TempDirGuard::new("emumble-update-uptodate");
    let target = temp.path().join("emumble");
    std::fs::write(&target, b"unchanged").expect("old");
    let mut routes = HashMap::new();
    routes.insert(
        API_URL.to_owned(),
        Ok(HttpResponse {
            status: 200,
            headers: Vec::new(),
            body: release_json("v0.1.0", "https://downloads.example.test/x").into_bytes(),
        }),
    );
    let (mut bridge, mut ui, _mock) = start_bridge(&target, routes);
    let handle = bridge.handle();
    handle
        .send_command(BackendCommand::CheckForUpdates { auto_install: true })
        .expect("check");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.update_status.phase == UpdatePhaseDto::UpToDate
    }));
    assert_eq!(std::fs::read(&target).expect("read"), b"unchanged");
    bridge.shutdown();

    let (mut bridge, mut ui, _mock) = start_bridge(&target, HashMap::new());
    let handle = bridge.handle();
    handle
        .send_command(BackendCommand::InstallUpdate)
        .expect("install");
    assert!(wait_until(TEST_WAIT_TIMEOUT, || {
        let _ = handle.drain_events(&mut ui);
        ui.update_status.phase == UpdatePhaseDto::Failed
    }));
    assert_eq!(std::fs::read(&target).expect("read"), b"unchanged");
    assert!(
        ui.notifications
            .iter()
            .any(|(_, message)| message.contains("Update failed"))
    );
    bridge.shutdown();
}
