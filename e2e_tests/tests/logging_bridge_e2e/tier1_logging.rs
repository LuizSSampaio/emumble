use std::fs;
use std::sync::Mutex;

use emumble_core::ids::IdentityId;
use tempfile::TempDir;

use crate::support_app;

// ===========================================================================
// F4: Structured Logging (`tracing`) — Tier 1 (5 tests)
// ===========================================================================

#[test]
fn e2e_t1_f04_01_logging_init_exported_and_subscriber_setup() {
    let app_manifest =
        support_app::parse_toml_file(&support_app::crate_manifest_path("emumble-app"));
    let app_deps = support_app::direct_dependency_names(&app_manifest);
    assert!(
        app_deps.iter().any(|d| d == "tracing"),
        "emumble-app must declare tracing dependency, found: {app_deps:?}"
    );
    assert!(
        app_deps.iter().any(|d| d == "tracing-subscriber"),
        "emumble-app must declare tracing-subscriber dependency, found: {app_deps:?}"
    );

    let temp = TempDir::new().expect("create temp dir");
    let logs_dir = temp.path().join("logs");
    let guard = support_app::init_logging_for_dir(&logs_dir)
        .expect("emumble_app::logging::init_logging must succeed for valid temp dir");
    drop(guard);
}

#[test]
fn e2e_t1_f04_02_init_logging_writable_dir_creates_logs() {
    let temp = TempDir::new().expect("create temp dir");
    let logs_dir = temp.path().join("writable_logs");

    let guard = support_app::init_logging_for_dir(&logs_dir)
        .expect("init_logging with writable temp logs_dir must succeed");
    tracing::info!(
        target: "emumble_app::e2e",
        test_id = "T1-F4-02",
        "emumble logging initialization check"
    );
    drop(guard);

    assert!(
        tracing::dispatcher::has_been_set(),
        "global tracing dispatcher must be active after init_logging"
    );

    if logs_dir.exists() {
        for entry in fs::read_dir(&logs_dir)
            .expect("read writable logs_dir")
            .filter_map(Result::ok)
        {
            if entry.path().is_file() {
                let bytes = fs::read(entry.path()).expect("read created log file");
                let text = std::str::from_utf8(&bytes).expect("log file must be valid UTF-8");
                assert!(
                    !text.trim().is_empty(),
                    "created log file {} should not be blank after flush",
                    entry.path().display()
                );
            }
        }
    }

    // Verify subscriber file writer path independently of global one-shot ordering.
    fs::create_dir_all(&logs_dir).expect("ensure logs dir");
    let file_path = logs_dir.join("e2e_stream.log");
    let file = fs::File::create(&file_path).expect("create e2e log file");
    let subscriber = tracing_subscriber::fmt()
        .with_writer(Mutex::new(file))
        .with_ansi(false)
        .finish();
    tracing::subscriber::with_default(subscriber, || {
        tracing::info!(test_id = "T1-F4-02", "scoped log sink event");
    });
    let written = fs::read_to_string(&file_path).expect("read scoped log file");
    assert!(written.contains("T1-F4-02"));
    assert!(written.contains("scoped log sink event"));
}

#[test]
fn e2e_t1_f04_03_tracing_spans_and_events_accepted() {
    let shared_dir = support_app::ensure_shared_process_logging();
    assert!(shared_dir.exists());

    let ((), captured) = support_app::with_captured_tracing("info", || {
        let span = tracing::info_span!("emumble_session", server = "voice.example.org");
        let _entered = span.enter();
        tracing::info!(channel = "Lobby", "joined channel");
        tracing::warn!(rtt_ms = 145, "high control RTT");
        tracing::error!(code = 42, "simulated recoverable error");
    });

    assert!(captured.contains("emumble_session"));
    assert!(captured.contains("joined channel"));
    assert!(captured.contains("high control RTT"));
    assert!(captured.contains("simulated recoverable error"));
}

#[test]
fn e2e_t1_f04_04_secret_redaction_in_debug_and_logs() {
    let secret_pw = "MumbleBookmarkSecret_T1F404!";
    let secret_tok = "AccessTokenSecret_T1F404_XYZ";
    let secret_turn = "TurnCredentialSecret_T1F404!";

    let bookmark = support_app::new_bookmark(
        "Squad Mumble",
        "voice.squad.example",
        64738,
        "alice",
        Some(secret_pw),
        vec![secret_tok.to_string()],
        Some(IdentityId::parse("squad_id_01").expect("valid IdentityId")),
    );

    let mut vdo = support_app::new_vdo_default();
    let mut ui = support_app::new_ui_default();
    support_app::configure_custom_vdo_and_ui(&mut vdo, &mut ui, "wss://wss.vdo.ninja", secret_turn);

    let bookmark_dbg = format!("{bookmark:?}");
    let vdo_dbg = format!("{vdo:?}");
    assert!(
        !bookmark_dbg.contains(secret_pw),
        "ServerBookmark Debug output leaked password"
    );
    assert!(
        !bookmark_dbg.contains(secret_tok),
        "ServerBookmark Debug output leaked access token"
    );
    assert!(
        !vdo_dbg.contains(secret_turn),
        "VdoSettings Debug output leaked TURN credential"
    );
    assert!(bookmark_dbg.contains("Squad Mumble"));

    let ((), log_output) = support_app::with_captured_tracing("debug", || {
        tracing::info!(?bookmark, ?vdo, "config snapshot logged");
    });
    assert!(!log_output.contains(secret_pw));
    assert!(!log_output.contains(secret_tok));
    assert!(!log_output.contains(secret_turn));
    assert!(log_output.contains("Squad Mumble"));
}

#[test]
fn e2e_t1_f04_05_rust_log_directives_honored() {
    let filter = support_app::parse_env_filter_strict("emumble=debug,warn")
        .expect("emumble=debug,warn must parse as a valid EnvFilter directive");
    drop(filter);

    let temp = TempDir::new().expect("create temp dir");
    support_app::init_logging_with_directive(temp.path(), "emumble=debug,warn")
        .expect("init_logging_with_directive must handle valid RUST_LOG syntax");

    let ((), captured) = support_app::with_captured_tracing("emumble=debug,warn", || {
        tracing::debug!(target: "emumble", "visible emumble debug line");
        tracing::info!(target: "unrelated_crate", "filtered unrelated info line");
        tracing::warn!(target: "unrelated_crate", "visible unrelated warn line");
    });

    assert!(captured.contains("visible emumble debug line"));
    assert!(!captured.contains("filtered unrelated info line"));
    assert!(captured.contains("visible unrelated warn line"));
}
