use std::fs;
use std::process::Command;
use std::time::{Duration, Instant};

use emumble_core::error::EmumbleError;
use emumble_core::events::BackendCommand;
use emumble_core::ids::ServerEndpointKey;
use tempfile::TempDir;

use crate::support_app;

#[test]
fn e2e_t4_01_cold_start_init_and_bridge_lifecycle() {
    let temp = TempDir::new().expect("create temp dir");
    let paths = support_app::linux_paths_for_temp(temp.path()).expect("resolve isolated paths");

    let log_guard = support_app::init_logging_for_dir(&paths.logs_dir)
        .expect("init_logging in isolated logs_dir must succeed");
    tracing::info!(test_id = "T4-01", "cold start workflow starting");

    let store = support_app::open_store(paths.clone()).expect("open fresh ConfigStore");
    assert!(support_app::store_bookmarks(&store).is_empty());
    assert!(support_app::store_list_identities(&store).is_empty());
    assert_eq!(
        support_app::vdo_signaling_url(&support_app::store_vdo_settings(&store)),
        "wss://wss.vdo.ninja"
    );
    let audio = support_app::store_audio_settings(&store);
    assert!((support_app::audio_master_gain(&audio) - 1.0).abs() < f32::EPSILON);

    let mut rt = support_app::build_headless_rune_app_runtime();
    let deadline = Instant::now() + Duration::from_secs(2);
    while !rt.state.saw_backend_ready && Instant::now() < deadline {
        let _ = rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        rt.state.saw_backend_ready,
        "cold start bridge must deliver BackendReady to Rune state"
    );

    if let Some(handle) = rt.state.handle.as_ref() {
        let _ = handle.send_command(BackendCommand::Shutdown);
    }
    if let Some(mut bridge) = rt.state.bridge.take() {
        bridge.shutdown();
    }

    // Optional headless CLI smoke check when the `emumble` binary is compiled.
    if let Some(bin) = support_app::compiled_emumble_binary() {
        let tree_out = temp.path().join("cold_start_tree.json");
        let mut child = Command::new(&bin)
            .arg("--tree")
            .arg(&tree_out)
            .arg("--settle")
            .env("HOME", temp.path().join("bin_home"))
            .env("XDG_CONFIG_HOME", temp.path().join("bin_cfg"))
            .env("XDG_DATA_HOME", temp.path().join("bin_data"))
            .env("XDG_STATE_HOME", temp.path().join("bin_state"))
            .env("RUST_LOG", "info")
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .spawn()
            .expect("spawn emumble binary");

        let wait_deadline = Instant::now() + Duration::from_secs(5);
        let status = loop {
            if let Some(status) = child.try_wait().expect("poll child status") {
                break Some(status);
            }
            if Instant::now() >= wait_deadline {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            std::thread::sleep(Duration::from_millis(25));
        };
        if let Some(status) = status
            && tree_out.exists()
        {
            assert!(
                status.success(),
                "emumble --tree exited unsuccessfully: {status}"
            );
            let json_raw = fs::read_to_string(&tree_out).expect("read --tree JSON");
            let parsed: serde_json::Value =
                serde_json::from_str(&json_raw).expect("valid --tree JSON");
            assert!(!parsed.is_null());
        }
    }

    drop(log_guard);
}

#[test]
fn e2e_t4_08_multi_session_bridge_lifecycle_with_domain_stubs() {
    let temp = TempDir::new().expect("create temp dir");
    let logs_dir = temp.path().join("logs");
    let guard = support_app::init_logging_for_dir(&logs_dir).expect("init logging");

    let mut rt = support_app::build_headless_rune_app_runtime();
    let deadline = Instant::now() + Duration::from_secs(2);
    while !rt.state.saw_backend_ready && Instant::now() < deadline {
        let _ = rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(rt.state.saw_backend_ready);

    let handle = rt.state.handle.clone().expect("bridge handle");
    let endpoint = ServerEndpointKey::new("workflow-t408.example.org", 64738).expect("endpoint");
    handle
        .send_command(support_app::make_connect_command(endpoint, None))
        .expect("send connect");

    match support_app::exercise_mumble_stub() {
        Ok(()) | Err(EmumbleError::Protocol(_)) => {}
        Err(other) => panic!("unexpected mumble stub error: {other:?}"),
    }
    match support_app::exercise_audio_stub() {
        Ok(()) | Err(EmumbleError::Audio(_)) => {}
        Err(other) => panic!("unexpected audio stub error: {other:?}"),
    }
    match support_app::exercise_media_stub() {
        Ok(()) | Err(EmumbleError::Media(_)) => {}
        Err(other) => panic!("unexpected media stub error: {other:?}"),
    }
    match support_app::exercise_vdo_stub() {
        Ok(()) | Err(EmumbleError::Vdo(_)) => {}
        Err(other) => panic!("unexpected vdo stub error: {other:?}"),
    }

    for _ in 0..6 {
        let _ = rt.frame(1.0 / 60.0);
        std::thread::sleep(Duration::from_millis(5));
    }
    handle
        .send_command(BackendCommand::Disconnect)
        .expect("send disconnect");
    let _ = rt.frame(1.0 / 60.0);

    assert!(rt.state.poll_calls >= 2);
    assert!(
        rt.state
            .setup_wakes
            .load(std::sync::atomic::Ordering::Acquire)
            >= 1
    );

    if let Some(mut bridge) = rt.state.bridge.take() {
        let t0 = Instant::now();
        bridge.shutdown();
        assert!(t0.elapsed() < Duration::from_secs(2));
    }

    if let Some(bin) = support_app::compiled_emumble_binary() {
        let out = Command::new(&bin)
            .arg("--help")
            .env("HOME", temp.path().join("help_home"))
            .env("XDG_CONFIG_HOME", temp.path().join("help_cfg"))
            .env("XDG_DATA_HOME", temp.path().join("help_data"))
            .env("XDG_STATE_HOME", temp.path().join("help_state"))
            .env_remove("DISPLAY")
            .env_remove("WAYLAND_DISPLAY")
            .output()
            .expect("run emumble --help");
        if out.status.success() {
            let combined = format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            );
            assert!(!combined.trim().is_empty());
        }
    }
    drop(guard);
}
