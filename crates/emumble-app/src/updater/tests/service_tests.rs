use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

use super::support::{MockHttp, ok_response};
use crate::updater::{
    ASSET_MAX_BYTES, GITHUB_LATEST_RELEASE_URL, HttpResponse, RELEASE_JSON_MAX_BYTES, UpdateError,
    UpdatePlatform, UpdateService,
};
use emumble_core::UpdateStatusDto;

const API_URL: &str = "https://api.example.test/releases/latest";
const ASSET_URL: &str = "https://downloads.example.test/emumble-linux-x64";
const WINDOWS_URL: &str = "https://downloads.example.test/emumble-windows-x64.exe";

fn temp_target(name: &str) -> (PathBuf, PathBuf) {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "emumble-updater-service-{}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
        seq
    ));
    fs::create_dir_all(&dir).expect("mkdir");
    let target = dir.join(name);
    (dir, target)
}

fn release_json(tag: &str, asset_name: &str, url: &str, digest: Option<&str>) -> String {
    let digest_field = digest
        .map(|d| format!(r#","digest":"{d}""#))
        .unwrap_or_default();
    format!(
        r#"{{"tag_name":"{tag}","html_url":"https://github.com/x/releases/tag/{tag}","assets":[{{"name":"{asset_name}","browser_download_url":"{url}","size":null{digest_field}}}]}}"#
    )
}

fn service(
    current: &str,
    target: PathBuf,
    routes: HashMap<String, Result<HttpResponse, UpdateError>>,
) -> (Arc<MockHttp>, UpdateService) {
    let mock = MockHttp::new(routes);
    let http: Arc<dyn crate::updater::UpdateHttp> = mock.clone();
    let svc = UpdateService::new(current, UpdatePlatform::Linux, target, http, API_URL);
    (mock, svc)
}

#[test]
fn check_reports_available_update_and_selected_asset() {
    let (dir, target) = temp_target("emumble");
    let mut routes = HashMap::new();
    routes.insert(
        API_URL.to_owned(),
        Ok(ok_response(release_json(
            "v0.2.0",
            "emumble-linux-x64",
            ASSET_URL,
            None,
        ))),
    );
    let (mock, svc) = service("0.1.0", target, routes);
    let check = futures_lite_block_on(svc.check()).expect("check");
    assert!(check.update_available);
    assert_eq!(check.current_version, "0.1.0");
    assert_eq!(check.latest_version, "0.2.0");
    assert_eq!(
        check.release_url.as_deref(),
        Some("https://github.com/x/releases/tag/v0.2.0")
    );
    assert_eq!(
        check.asset.as_ref().map(|a| a.name.as_str()),
        Some("emumble-linux-x64")
    );
    let requests = mock.requests();
    assert_eq!(requests, vec![(API_URL.to_owned(), RELEASE_JSON_MAX_BYTES)]);
    fs::remove_dir_all(dir).expect("cleanup");
}

#[test]
fn check_reports_up_to_date_for_same_or_older_release() {
    for tag in ["v0.1.0", "v0.0.9"] {
        let (dir, target) = temp_target("emumble");
        let mut routes = HashMap::new();
        routes.insert(
            API_URL.to_owned(),
            Ok(ok_response(release_json(
                tag,
                "emumble-linux-x64",
                ASSET_URL,
                None,
            ))),
        );
        let (_mock, svc) = service("0.1.0", target, routes);
        let check = futures_lite_block_on(svc.check()).expect("check");
        assert!(!check.update_available, "tag {tag}");
        assert!(check.asset.is_none());
        fs::remove_dir_all(dir).expect("cleanup");
    }
}

#[test]
fn check_maps_http_and_metadata_failures() {
    let (dir, target) = temp_target("emumble");
    let mut routes = HashMap::new();
    routes.insert(
        API_URL.to_owned(),
        Ok(HttpResponse {
            status: 404,
            headers: Vec::new(),
            body: Vec::new(),
        }),
    );
    let (_mock, svc) = service("0.1.0", target.clone(), routes);
    assert!(matches!(
        futures_lite_block_on(svc.check()),
        Err(UpdateError::Http(_))
    ));

    let mut routes = HashMap::new();
    routes.insert(API_URL.to_owned(), Ok(ok_response("not-json")));
    let (_mock, svc) = service("0.1.0", target.clone(), routes);
    assert!(matches!(
        futures_lite_block_on(svc.check()),
        Err(UpdateError::Parse(_))
    ));

    let mut routes = HashMap::new();
    routes.insert(
        API_URL.to_owned(),
        Ok(ok_response(release_json(
            "v9.0.0",
            "only-windows.exe",
            WINDOWS_URL,
            None,
        ))),
    );
    let (_mock, svc) = service("0.1.0", target, routes);
    assert!(matches!(
        futures_lite_block_on(svc.check()),
        Err(UpdateError::NoAsset(_))
    ));
    fs::remove_dir_all(dir).expect("cleanup");
}

#[test]
fn install_downloads_verifies_digest_and_replaces_executable() {
    let (dir, target) = temp_target("emumble");
    fs::write(&target, b"old").expect("old");
    let new_bytes = b"new-binary-payload";
    let digest = format!("sha256:{}", hex::encode(Sha256::digest(new_bytes)));
    let mut routes = HashMap::new();
    routes.insert(
        API_URL.to_owned(),
        Ok(ok_response(release_json(
            "v0.2.0",
            "emumble-linux-x64",
            ASSET_URL,
            Some(&digest),
        ))),
    );
    routes.insert(ASSET_URL.to_owned(), Ok(ok_response(new_bytes)));
    let (mock, svc) = service("0.1.0", target.clone(), routes);
    let check = futures_lite_block_on(svc.check()).expect("check");
    let version = futures_lite_block_on(svc.install(&check)).expect("install");
    assert_eq!(version, "0.2.0");
    assert_eq!(fs::read(&target).expect("read"), new_bytes);
    let requests = mock.requests();
    assert_eq!(requests[1], (ASSET_URL.to_owned(), ASSET_MAX_BYTES));
    fs::remove_dir_all(dir).expect("cleanup");
}

#[test]
fn install_rejects_checksum_mismatch_and_bad_downloads_without_clobbering() {
    let (dir, target) = temp_target("emumble");
    fs::write(&target, b"old").expect("old");
    let digest = format!("sha256:{}", "0".repeat(64));
    let mut routes = HashMap::new();
    routes.insert(
        API_URL.to_owned(),
        Ok(ok_response(release_json(
            "v0.2.0",
            "emumble-linux-x64",
            ASSET_URL,
            Some(&digest),
        ))),
    );
    routes.insert(ASSET_URL.to_owned(), Ok(ok_response(b"new")));
    let (_mock, svc) = service("0.1.0", target.clone(), routes);
    let check = futures_lite_block_on(svc.check()).expect("check");
    assert!(matches!(
        futures_lite_block_on(svc.install(&check)),
        Err(UpdateError::Checksum(_))
    ));
    assert_eq!(fs::read(&target).expect("read"), b"old");

    let mut routes = HashMap::new();
    routes.insert(
        API_URL.to_owned(),
        Ok(ok_response(release_json(
            "v0.2.0",
            "emumble-linux-x64",
            "http://insecure.example/x",
            None,
        ))),
    );
    let (_mock, svc) = service("0.1.0", target.clone(), routes);
    let check = futures_lite_block_on(svc.check()).expect("check");
    assert!(matches!(
        futures_lite_block_on(svc.install(&check)),
        Err(UpdateError::Http(_))
    ));

    let mut routes = HashMap::new();
    routes.insert(
        API_URL.to_owned(),
        Ok(ok_response(release_json(
            "v0.2.0",
            "emumble-linux-x64",
            ASSET_URL,
            None,
        ))),
    );
    routes.insert(ASSET_URL.to_owned(), Ok(ok_response(Vec::new())));
    let (_mock, svc) = service("0.1.0", target.clone(), routes);
    let check = futures_lite_block_on(svc.check()).expect("check");
    assert!(matches!(
        futures_lite_block_on(svc.install(&check)),
        Err(UpdateError::Io(_))
    ));
    assert_eq!(fs::read(&target).expect("read"), b"old");

    let (_mock, svc) = service("0.1.0", target, HashMap::new());
    let empty_check = crate::updater::UpdateCheck {
        current_version: "0.1.0".to_owned(),
        latest_version: "0.2.0".to_owned(),
        update_available: true,
        release_url: None,
        asset: None,
    };
    assert!(matches!(
        futures_lite_block_on(svc.install(&empty_check)),
        Err(UpdateError::NoAsset(_))
    ));
    fs::remove_dir_all(dir).expect("cleanup");
}

#[test]
fn busy_guard_and_constants_are_sane() {
    let mock = MockHttp::new(HashMap::new());
    let http: Arc<dyn crate::updater::UpdateHttp> = mock;
    let svc = UpdateService::new(
        "0.1.0",
        UpdatePlatform::Linux,
        "emumble",
        http,
        GITHUB_LATEST_RELEASE_URL,
    );
    assert_eq!(svc.current_version(), "0.1.0");
    assert!(svc.try_acquire());
    assert!(!svc.try_acquire());
    svc.release();
    assert!(svc.try_acquire());
    svc.release();
    assert_eq!(UpdatePlatform::Linux.label(), "Linux");
    assert_eq!(
        UpdateStatusDto::failed("x").phase,
        emumble_core::UpdatePhaseDto::Failed
    );
    assert_eq!(ASSET_MAX_BYTES, 256 * 1024 * 1024);
}

fn futures_lite_block_on<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("test runtime")
        .block_on(future)
}
