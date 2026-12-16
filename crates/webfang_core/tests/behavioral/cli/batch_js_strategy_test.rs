//! Behavioral tests: `--batch --js-strategy hybrid|full` honors the flag
//! (#3489, epic #3569 fase 3 T5).
//!
//! Chosen outcome (ODD S4): **observed escalation or refusal 78 — never a
//! silent Static after a green preflight**.
//!
//! - Hybrid without the obscura binary reachable from the child's PATH:
//!   the preflight gate fails fast with exit 78 and a message naming
//!   `--js-strategy` (the #3489 defect was a green gate followed by a
//!   silent `JsStrategy::Static` downgrade).
//! - The inert-flag warning names `--user-agent` when the operator sets it
//!   on a batch run (T4's exhaustiveness, observable through the CLI).
//!
//! No real render here: the real-binary escalation is the CI
//! `obscura-hybrid` job's contract (pinned obscura 0.2.7 + JS-shell
//! fixture); this suite stays machine-independent by refusing BEFORE any
//! network or subprocess.
//!
//! Loopback fixture URLs are refused by the production SSRF guards, so the
//! spawned binary arms ONLY the documented test-only hatches (child env
//! only, same posture as `batch_delay_pacing.rs`).

use crate::{spawn_budgeted, std_cmd};
use webfang_core::domain::ssrf_guard::{
    DISABLE_ENTRY_GUARD_ENV as ENTRY_HATCH, DISABLE_VALIDATING_RESOLVER_ENV as RESOLVER_HATCH,
};

/// Spawn `--batch` with `--js-strategy hybrid` and a PATH that cannot
/// resolve obscura (the harness's sanitizer strips ambient env; this PATH
/// is the child's whole world). The gate must refuse BEFORE any fetch.
#[tokio::test]
async fn batch_hybrid_without_obscura_refuses_78_naming_the_flag() {
    let base = "http://127.0.0.1:9"; // never dialed: the gate fires first
    let mut batch_cmd = std_cmd();
    batch_cmd
        .env(RESOLVER_HATCH, "1")
        .env("PATH", "/nonexistent-obscura-empty-path")
        .arg("--batch")
        .arg("--js-strategy")
        .arg("hybrid")
        .arg("--ignore-robots")
        .arg("--output")
        .arg("/tmp");
    let output = spawn_budgeted(
        "batch_hybrid_refusal",
        batch_cmd,
        Some(format!("{base}/p0\n").as_bytes()),
    )
    .await;

    assert_eq!(
        output.status.code(),
        Some(78),
        "a missing obscura binary is a configuration error (exit 78), never a silent run; \
         stderr:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("--js-strategy"),
        "the refusal must name --js-strategy so the operator knows which flag to fix: {stderr}"
    );
    assert!(
        stderr.contains("obscura"),
        "the refusal must name the missing dependency: {stderr}"
    );
}

/// `--js-strategy full` without Chrome in the child's PATH: the same
/// fail-fast contract (exit 78), message naming `--js-strategy`.
#[tokio::test]
async fn batch_full_without_chrome_refuses_78_naming_the_flag() {
    let base = "http://127.0.0.1:9"; // never dialed: the gate fires first
    let mut batch_cmd = std_cmd();
    batch_cmd
        .env(RESOLVER_HATCH, "1")
        .env("PATH", "/nonexistent-chrome-empty-path")
        .arg("--batch")
        .arg("--js-strategy")
        .arg("full")
        .arg("--ignore-robots")
        .arg("--output")
        .arg("/tmp");
    let output = spawn_budgeted(
        "batch_full_refusal",
        batch_cmd,
        Some(format!("{base}/p0\n").as_bytes()),
    )
    .await;

    assert_eq!(
        output.status.code(),
        Some(78),
        "a missing Chrome binary is a configuration error (exit 78); \
         stderr:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("--js-strategy"),
        "the refusal must name --js-strategy: {stderr}"
    );
    // The message depends on the build: without the `chromium` feature the
    // gate refuses on the feature itself ("requires a binary built with the
    // `chromium` feature"); with it, the PATH probe refuses with "requires
    // Google Chrome installed" (the CI runner's shape). Both name
    // --js-strategy and both are exit 78 — assert the shared part.
    let lowered = stderr.to_lowercase();
    assert!(
        lowered.contains("chrome") || lowered.contains("chromium"),
        "the refusal must name the Chrome/chromium dependency (feature gate or PATH probe): \
         {stderr}"
    );
}

/// T4's exhaustiveness is observable through the CLI: `--batch
/// --user-agent X` runs (the flag is inert but HONEST about it) and its
/// stderr names `--user-agent` in the ignored-flags warning.
#[cfg_attr(miri, ignore)] // btls/wreq FFI (BoringSSL TLS_method) not supported by Miri
#[tokio::test]
async fn batch_names_the_user_agent_flag_it_ignores() {
    let t = crate::BehavioralTest::new().await;
    for route in ["/p0", "/p1"] {
        wiremock::Mock::given(wiremock::matchers::method("GET"))
            .and(wiremock::matchers::path(route))
            .respond_with(
                wiremock::ResponseTemplate::new(200).set_body_string(
                    "<html><body><article><h1>Pace</h1><p>Substantive body text so the                      extractor keeps the page and the batch run reports two pages.</p>                     </article></body></html>",
                ),
            )
            .mount(&t.server)
            .await;
    }
    let base = t.server.uri();
    let mut batch_cmd = std_cmd();
    batch_cmd
        .env(ENTRY_HATCH, "1")
        .env(RESOLVER_HATCH, "1")
        .arg("--batch")
        .arg("--user-agent")
        .arg("batch-inert-probe")
        .arg("--ignore-robots")
        .arg("--delay-ms")
        .arg("0")
        .arg("--output")
        .arg(t.out.path());
    let stdin_urls = format!("{base}/p0\n{base}/p1\n");
    let output = spawn_budgeted("batch_inert_ua", batch_cmd, Some(stdin_urls.as_bytes())).await;
    assert!(
        output.status.success(),
        "an inert --user-agent is a warning, not an error; stderr:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("--user-agent"),
        "the batch run must NAME the ignored --user-agent instead of silently dropping it \
         (#3489): {stderr}"
    );
}
