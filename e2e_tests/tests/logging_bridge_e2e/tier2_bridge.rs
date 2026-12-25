use std::time::{Duration, Instant};

use emumble_core::events::{BackendCommand, ConnectionPhase};
use emumble_core::ids::ServerEndpointKey;

use crate::support_app;

// ===========================================================================
// F5: Async-to-UI Bridge (`tokio` <-> `rune`) — Tier 2 (5 tests)
// ===========================================================================

#[test]
fn e2e_t2_f05_01_idle_poll_non_blocking_returns_false() {
    let mut harness = support_app::BridgeHarness::start().expect("start UiBridge");
    assert!(harness.wait_until_state(Duration::from_secs(2), support_app::app_state_backend_ready));
    // Drain any remaining startup events.
    while harness.poll_into_state() {}

    let mut min_elapsed = Duration::MAX;
    for _ in 0..5 {
        let start = Instant::now();
        let changed = harness.poll_into_state();
        let elapsed = start.elapsed();
        if elapsed < min_elapsed {
            min_elapsed = elapsed;
        }
        assert!(
            !changed,
            "idle UiBridge poll with empty queue must return false"
        );
    }
    assert!(
        min_elapsed < Duration::from_millis(5),
        "idle poll must be non-blocking (<5ms), best sample took {min_elapsed:?}"
    );

    harness.shutdown().expect("shutdown UiBridge");
}

#[test]
fn e2e_t2_f05_02_disconnect_when_disconnected_and_tofu_reject() {
    let mut harness = support_app::BridgeHarness::start().expect("start UiBridge");
    assert!(harness.wait_until_state(Duration::from_secs(2), support_app::app_state_backend_ready));

    harness
        .send(BackendCommand::Disconnect)
        .expect("Disconnect while disconnected must be accepted");

    let endpoint = ServerEndpointKey::new("tofu.example.org", 64738).expect("valid endpoint");
    harness
        .send(BackendCommand::TofuDecision {
            endpoint,
            sha256_hex: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
                .to_string(),
            remember: false,
            accept: false,
        })
        .expect("TofuDecision accept=false must be accepted cleanly");

    std::thread::sleep(Duration::from_millis(40));
    let _ = harness.poll_into_state();
    assert_ne!(
        support_app::app_state_phase(harness.state()),
        ConnectionPhase::Connected,
        "rejected TOFU decision must never transition state to Connected"
    );

    harness.shutdown().expect("shutdown UiBridge");
}

#[test]
fn e2e_t2_f05_03_burst_commands_events_no_deadlock() {
    let mut harness = support_app::BridgeHarness::start().expect("start UiBridge");
    assert!(harness.wait_until_state(Duration::from_secs(2), support_app::app_state_backend_ready));

    let handle = harness.handle();
    let start = Instant::now();
    for idx in 0..250u16 {
        if idx % 2 == 0 {
            let endpoint =
                ServerEndpointKey::new("burst.example.org", 64738).expect("valid endpoint");
            let _ = handle.send_command(support_app::make_connect_command(endpoint, None));
        } else {
            let _ = handle.send_command(BackendCommand::Disconnect);
        }
        if idx % 25 == 0 {
            let _ = harness.poll_into_state();
        }
    }

    assert!(
        start.elapsed() < Duration::from_secs(5),
        "250-command burst stalled UI thread: {:?}",
        start.elapsed()
    );
    harness
        .shutdown()
        .expect("shutdown after 250-command burst must succeed");
}

#[test]
fn e2e_t2_f05_04_command_after_shutdown_handled_gracefully() {
    let mut harness = support_app::BridgeHarness::start().expect("start UiBridge");
    assert!(harness.wait_until_state(Duration::from_secs(2), support_app::app_state_backend_ready));

    let dangling_handle = harness.handle();
    harness.shutdown().expect("shutdown UiBridge");

    // Must not panic when sending into a shut-down bridge channel.
    for cmd in [BackendCommand::Disconnect, BackendCommand::Shutdown] {
        if let Err(err) = dangling_handle.send_command(cmd) {
            assert!(!err.to_string().is_empty());
        }
    }
}

#[test]
fn e2e_t2_f05_05_concurrent_bridge_handles_deliver_without_losing_wakeups() {
    let mut harness = support_app::BridgeHarness::start().expect("start UiBridge");
    assert!(harness.wait_until_state(Duration::from_secs(2), support_app::app_state_backend_ready));

    let wakes_before = harness.waker().count();
    let handle = harness.handle();
    std::thread::scope(|scope| {
        for tid in 0..8u16 {
            let h = handle.clone();
            scope.spawn(move || {
                for step in 0..5u16 {
                    let endpoint =
                        ServerEndpointKey::new(format!("node-{tid}.example.org"), 64738 + step)
                            .expect("valid endpoint");
                    let _ = h.send_command(support_app::make_connect_command(endpoint, None));
                    let _ = h.send_command(BackendCommand::Disconnect);
                }
            });
        }
    });

    assert!(
        harness
            .waker()
            .wait_for_at_least(wakes_before + 1, Duration::from_secs(5)),
        "concurrent BridgeHandle senders must wake UI via UiWaker"
    );
    let _ = harness.poll_into_state();
    harness.shutdown().expect("shutdown after concurrent sends");
}
