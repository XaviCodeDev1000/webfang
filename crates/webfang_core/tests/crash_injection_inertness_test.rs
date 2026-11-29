//! Inertness contract for the crash-injection harness (T1B, #3148).
//!
//! A build compiled WITHOUT the `crash-injection` feature must not carry the
//! self-kill mechanism at all: `WEBFANG_CRASH_AT` is never read, no point
//! arms, no point kills, and the harness never warns. This is the regression
//! guard for the A0 execution finding (issue #3134): the harness was live and
//! armed from env in a release binary, and an unparseable spec was discarded
//! silently. Compiled only when the feature is OFF — the crash-matrix test
//! files are its mirror image (they compile only when it is ON).

#![cfg(not(feature = "crash-injection"))]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

#[path = "common/mod.rs"]
mod common;

// Gated exactly like the test that consumes them: the binary half of the
// contract reasons about SIGNAL death, so it is unix-only, and on
// x86_64-pc-windows-gnu these imports would be orphaned (unused imports are
// fatal under `-D warnings` in the cfg(windows) cross-lint job).
#[cfg(unix)]
use common::cli_harness::{
    mount_single_page_site, spawn_webfang_with, wait_exit, wait_for_page_fetches, BehavioralTest,
};
#[cfg(unix)]
use tempfile::TempDir;

use webfang_core::cli::crash_points::{arm_from_env, hit, is_armed_for, ENV_VAR, MID_FETCH};

/// The unit half of the contract: with the env var set to a VALID spec, a
/// feature-off build arms nothing and `hit` cannot kill. The `hit` call is
/// only reached once the arming assertion passed — at HEAD (mechanism live)
/// this test fails on the assertion, never on a self-kill.
#[test]
fn arming_and_hitting_are_no_ops_without_the_feature() {
    let _guard = webfang_test_utils::EnvGuard::with(&[(ENV_VAR, MID_FETCH)]);
    arm_from_env();
    assert!(
        !is_armed_for(MID_FETCH),
        "a feature-off build must not arm any crash point — {ENV_VAR} is dead by contract"
    );
    // Reaching this line proves the call cannot kill the process.
    hit(MID_FETCH);
}

/// The binary half of the contract: a run of the default binary (the test
/// harness builds it without the feature) with a valid spec set must complete
/// normally — no SIGKILL, no harness output. At HEAD this fails because the
/// mechanism is live: the child kills itself at the first fetch.
#[cfg(unix)]
#[tokio::test]
async fn a_valid_spec_cannot_kill_a_feature_off_build() {
    let t = BehavioralTest::new().await;
    mount_single_page_site(&t).await;
    let args = vec![
        "--url".to_string(),
        format!("{}/", t.server.uri()),
        "--single-page".to_string(),
        "--ignore-robots".to_string(),
        "--output".to_string(),
        t.out.path().display().to_string(),
        "--quiet".to_string(),
    ];
    let cache = TempDir::new().unwrap();
    let child = spawn_webfang_with(&args, cache.path(), "inertness run", |c| {
        c.env(ENV_VAR, MID_FETCH);
    });
    // The fetch completes, then `mid_fetch` would fire if the mechanism were
    // live — give that moment a wide margin before concluding.
    wait_for_page_fetches(&t.server, 1).await;
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    let (status, stderr) = wait_exit(child, "inertness run");
    assert!(
        status.success(),
        "a feature-off build must complete the run normally, got {status:?} — a \
         signal death here means the crash harness is live without the gate; \
         child stderr: {stderr}"
    );
    assert!(
        !stderr.contains("crash-injection harness"),
        "the harness must be compiled out without the feature; child stderr: {stderr}"
    );
}
