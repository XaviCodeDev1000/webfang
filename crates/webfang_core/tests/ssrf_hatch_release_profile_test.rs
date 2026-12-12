#![cfg(not(debug_assertions))]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

//! Release-profile execution pin for the SSRF env hatches (#3134, R14).
//!
//! #3134 asked for execution evidence, not `cfg` reading: is each
//! `WEBFANG_DISABLE_SSRF*` hatch live in a RELEASE binary? The manual
//! matrix run against the release `webfang` binary (loopback listener
//! under test control, 2026-12-12) answered CONDITIONALLY:
//!
//! | Hatch | Release behaviour (observed) |
//! |-------|------------------------------|
//! | `WEBFANG_DISABLE_SSRF_RESOLVER=1` | INERT — `localhost` → loopback still blocked at connect, 0 listener hits, identical to no-hatch control |
//! | `WEBFANG_DISABLE_SSRF_REDIRECT_GUARD=1` | INERT — 302 to a forbidden literal still stopped (terminal 302), only the seed hit |
//! | `WEBFANG_DISABLE_SSRF_ENTRY_GUARD=1` | LIVE BY DESIGN — literal loopback connects (exit 0, Markdown written) behind the loud once-per-run notice; any other value keeps the guard; hostname and redirect layers stay armed |
//! | `WEBFANG_MCP_DISABLE_SSRF=1`, `WEBFANG_DISABLE_SSRF=1` | No effect on the CLI binary (literal still blocked at entry) |
//!
//! This file pins that matrix against the release-profile binary so a
//! future profile/`cfg` change in either direction fails a test instead
//! of silently flipping the security posture. It compiles to nothing in
//! debug builds (`#![cfg(not(debug_assertions))]`) — the debug-profile
//! binary's identical inertness contract is already pinned by the S9
//! rows in `ssrf_rfc1918_e2e_test.rs`. Run explicitly:
//!
//! ```text
//! cargo nextest run --release --test ssrf_hatch_release_profile_test
//! ```
//!
//! Binary resolution mirrors `webfang_path()` in the shared harness but
//! for the `release/` directory: the sibling `webfang_cli` binary is not
//! produced by this crate's build, so a missing binary is built on
//! demand (`cargo build --release -p webfang_cli --bin webfang`), cached
//! per process like the harness resolver. Assertions follow the
//! `ssrf_rfc1918_e2e_test` shape (exit code + typed stderr + wiremock
//! request journal) because the contract under test is blocked-vs-
//! connected, not output rendering.

#[path = "common/mod.rs"]
mod common;

use std::path::PathBuf;
use std::process::Output;

use common::cli_harness::{assert_spawn_within_output_blocking, SPAWN_LATENCY_BUDGET};
use webfang_core::domain::ssrf_guard::{
    DISABLE_ENTRY_GUARD_ENV, DISABLE_REDIRECT_GUARD_ENV, DISABLE_VALIDATING_RESOLVER_ENV,
    LLM_SSRF_TEST_HATCH_ENV, WEBFANG_MCP_DISABLE_SSRF_ENV,
};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Every hatch variable this suite manipulates, removed from the child
/// environment unless a case sets it explicitly — the verdict must come
/// from the case, never from the developer shell that launched cargo.
const ALL_HATCHES: [&str; 5] = [
    DISABLE_ENTRY_GUARD_ENV,
    DISABLE_VALIDATING_RESOLVER_ENV,
    DISABLE_REDIRECT_GUARD_ENV,
    WEBFANG_MCP_DISABLE_SSRF_ENV,
    LLM_SSRF_TEST_HATCH_ENV,
];

/// Resolve the RELEASE `webfang` binary, building it on demand.
fn release_webfang_path() -> PathBuf {
    static PATH: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    PATH.get_or_init(resolve_release_webfang_path).clone()
}

fn resolve_release_webfang_path() -> PathBuf {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .expect("resolve workspace root")
        .to_path_buf();
    let target_dir = std::env::var("CARGO_TARGET_DIR")
        .map_or_else(|_| workspace_root.join("target"), PathBuf::from);
    let mut built = target_dir.join("release").join("webfang");
    if cfg!(windows) {
        built.set_extension("exe");
    }
    if built.is_file() {
        return built;
    }
    let cargo = option_env!("CARGO").unwrap_or("cargo");
    let output = std::process::Command::new(cargo)
        .args([
            "build",
            "--release",
            "-p",
            "webfang_cli",
            "--bin",
            "webfang",
        ])
        .current_dir(&workspace_root)
        .output()
        .expect("spawn cargo to build the release webfang binary");
    assert!(
        output.status.success() && built.is_file(),
        "cargo build --release -p webfang_cli --bin webfang failed; \
         expected {} to exist afterwards. stderr:\n{}",
        built.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    built
}

/// One budgeted scrape of `url` with exactly `hatches` set in the child's
/// environment (every other hatch explicitly removed).
async fn scrape_release(
    url: String,
    out: PathBuf,
    test_name: &'static str,
    hatches: Vec<(&'static str, &'static str)>,
) -> Output {
    assert_spawn_within_output_blocking(SPAWN_LATENCY_BUDGET, test_name, move |child| {
        let mut cmd = std::process::Command::new(release_webfang_path());
        for var in ALL_HATCHES {
            cmd.env_remove(var);
        }
        for &(var, value) in &hatches {
            cmd.env(var, value);
        }
        cmd.arg("--url")
            .arg(&url)
            .arg("--single-page")
            .arg("--ignore-robots")
            .arg("--output")
            .arg(&out)
            .arg("--timeout-secs")
            .arg("5")
            .arg("--max-retries")
            .arg("0");
        child.output(cmd)
    })
    .await
}

/// Mount the redirector used by the redirect-hatch case: seed `GET /redir`
/// answers 302 to a forbidden literal on port 9 (nothing listens), so a
/// followed hop and a stopped hop are distinguishable outcomes.
async fn mount_redirector(server: &MockServer) {
    Mock::given(method("GET"))
        .and(path("/redir"))
        .respond_with(
            ResponseTemplate::new(302).insert_header("location", "http://127.0.0.2:9/forbidden"),
        )
        .mount(server)
        .await;
}

fn collect_md_files(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(current) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "md") {
                found.push(path);
            }
        }
    }
    found
}

/// #3134 headline: the connect-time resolver hatch is inert in release.
/// The entry guard passes hostnames through, so only the resolver can
/// stop `localhost` → loopback; with the hatch set, a live hatch would
/// connect (listener hit, exit 0) and an inert one blocks pre-socket.
#[tokio::test]
async fn release_resolver_hatch_cannot_disarm_connect_guard() {
    let server = MockServer::start().await;
    let out = tempfile::TempDir::new().expect("temp output dir");
    let output = scrape_release(
        format!("http://localhost:{}/", server.address().port()),
        out.path().to_path_buf(),
        "release_resolver_hatch_cannot_disarm_connect_guard",
        vec![
            (DISABLE_VALIDATING_RESOLVER_ENV, "1"),
            (DISABLE_REDIRECT_GUARD_ENV, "1"),
        ],
    )
    .await;
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_eq!(
        output.status.code(),
        Some(69),
        "release resolver hatch must be inert: {stderr}"
    );
    assert!(
        stderr.contains("name resolution failed"),
        "rejection must be the resolver's typed DNS failure: {stderr}"
    );
    assert_eq!(
        server
            .received_requests()
            .await
            .expect("wiremock request journal")
            .len(),
        0,
        "no socket may open when the release resolver hatch is set"
    );
}

/// #3134: the redirect-guard hatch is inert in release. The entry hatch
/// is armed here only so the loopback seed request can reach the mock
/// and produce the 302 (the harness posture); the redirect stop itself
/// must stay armed despite `WEBFANG_DISABLE_SSRF_REDIRECT_GUARD=1`.
#[tokio::test]
async fn release_redirect_hatch_cannot_disarm_redirect_guard() {
    let server = MockServer::start().await;
    mount_redirector(&server).await;
    let out = tempfile::TempDir::new().expect("temp output dir");
    let output = scrape_release(
        format!("{}/redir", server.uri()),
        out.path().to_path_buf(),
        "release_redirect_hatch_cannot_disarm_redirect_guard",
        vec![
            (DISABLE_ENTRY_GUARD_ENV, "1"),
            (DISABLE_REDIRECT_GUARD_ENV, "1"),
        ],
    )
    .await;
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_eq!(
        output.status.code(),
        Some(69),
        "blocked redirect must fail the scrape in release: {stderr}"
    );
    assert!(
        stderr.contains("302"),
        "terminal 302 proves the hop was stopped, not followed: {stderr}"
    );
    assert_eq!(
        server
            .received_requests()
            .await
            .expect("wiremock request journal")
            .len(),
        1,
        "only the seed request may hit the listener"
    );
}

/// #3134 conditional half, pinned deliberately: the entry hatch IS live
/// in release (documented operator seam, #3080 notice), exact `"1"`
/// only, and loud. This test is the tripwire: removing the release
/// hatch or widening it past the literal-entry layer must be a
/// deliberate change to this file, never a silent `cfg` drift.
#[tokio::test]
async fn release_entry_hatch_is_live_narrow_and_loud() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_string(
            "<html><body><article><h1>Release Hatch Probe</h1><p>Filler \
             paragraph long enough so readability keeps this node and \
             scores it as the main article body, proving the scrape ran \
             end to end against the ephemeral local listener.</p>\
             </article></body></html>",
        ))
        .mount(&server)
        .await;

    // Armed ("1"): connects, writes Markdown, announces exactly once.
    let out = tempfile::TempDir::new().expect("temp output dir");
    let armed = scrape_release(
        server.uri(),
        out.path().to_path_buf(),
        "release_entry_hatch_is_live_narrow_and_loud_armed",
        vec![(DISABLE_ENTRY_GUARD_ENV, "1")],
    )
    .await;
    let armed_stderr = String::from_utf8_lossy(&armed.stderr).into_owned();
    assert!(
        armed.status.success(),
        "armed entry hatch must reach the loopback listener in release: \
         exit {:?}\nstderr:\n{armed_stderr}",
        armed.status.code()
    );
    assert_eq!(
        armed_stderr
            .matches("only the literal-IP entry rejection is disabled")
            .count(),
        1,
        "the armed hatch must announce its scope exactly once: {armed_stderr}"
    );
    assert!(
        !collect_md_files(out.path()).is_empty(),
        "armed run must write its Markdown artifact"
    );
    let hits_after_armed = server
        .received_requests()
        .await
        .expect("wiremock request journal")
        .len();
    assert!(
        hits_after_armed >= 1,
        "armed run must have dialed the listener"
    );

    // Any other value ("0"): guard stays armed, zero new hits.
    let disarmed = scrape_release(
        server.uri(),
        out.path().to_path_buf(),
        "release_entry_hatch_is_live_narrow_and_loud_disarmed",
        vec![(DISABLE_ENTRY_GUARD_ENV, "0")],
    )
    .await;
    let disarmed_stderr = String::from_utf8_lossy(&disarmed.stderr).into_owned();
    assert_eq!(
        disarmed.status.code(),
        Some(69),
        "entry hatch value other than \"1\" must keep the guard: {disarmed_stderr}"
    );
    assert_eq!(
        server
            .received_requests()
            .await
            .expect("wiremock request journal")
            .len(),
        hits_after_armed,
        "the disarmed run must not open a socket"
    );
}

/// #3134: the MCP and LLM hatch names mean nothing to the CLI binary in
/// any profile — setting both leaves the literal entry guard armed.
#[tokio::test]
async fn release_mcp_and_llm_hatch_names_do_not_affect_the_cli() {
    let server = MockServer::start().await;
    let out = tempfile::TempDir::new().expect("temp output dir");
    let output = scrape_release(
        server.uri(),
        out.path().to_path_buf(),
        "release_mcp_and_llm_hatch_names_do_not_affect_the_cli",
        vec![
            (WEBFANG_MCP_DISABLE_SSRF_ENV, "1"),
            (LLM_SSRF_TEST_HATCH_ENV, "1"),
        ],
    )
    .await;
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert_eq!(
        output.status.code(),
        Some(69),
        "MCP/LLM hatch names must not disarm the CLI entry guard: {stderr}"
    );
    assert!(
        stderr.contains("SSRF detected"),
        "typed literal rejection expected: {stderr}"
    );
    assert_eq!(
        server
            .received_requests()
            .await
            .expect("wiremock request journal")
            .len(),
        0,
        "no socket may open under MCP/LLM hatch names on the CLI"
    );
}
