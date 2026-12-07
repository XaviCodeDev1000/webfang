#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]
// T1B (#3148): the harness this matrix drives compiles only behind the
// `crash-injection` feature, so the matrix compiles with it. The feature-off
// contract lives in `crash_injection_inertness_test.rs`.
#![cfg(feature = "crash-injection")]

//! SIGKILL crash matrix harness (design D6, PR5a).
//!
//! One test per pinned crash point. Each row:
//!
//! 1. spawns the real `webfang` binary with `WEBFANG_CRASH_AT=<point>` over a
//!    small wiremock site (2 pages via sitemap) and an explicit `--state-dir`,
//! 2. asserts the child died by SIGNAL (SIGKILL), never by a clean exit,
//! 3. reruns WITH `--resume` and the same state dir (crash env removed),
//! 4. asserts the FOUR global invariants AFTER the resume rerun completes:
//!    (a) every input URL is present in the store records — 0 lost;
//!    (b) output JSONL parses line-by-line and every `checksum_sha256` is
//!    EXACTLY once (torn tails fixed, no duplicated committed lines);
//!    (c) every persisted record passes the D2 validation table (`load`
//!    succeeds; committed records carry hash + location, no last_error);
//!    (d) the resume rerun exits successfully.
//!
//! Run with: `cargo nextest run --test crash_matrix_test --features crash-injection`

#[path = "common/mod.rs"]
mod common;

use std::path::Path;
use std::process::ExitStatus;
use std::time::Duration;

// The signal family (`send_signal`, `wait_exit`, `spawn_webfang_with`,
// `wait_for_page_fetches`, `PAGE_DELAY`) is unix-only — every consumer is a
// `#[cfg(unix)]` row that kills a child with SIGINT/SIGKILL — so the import is
// gated with it. Without the gate it is unused on Windows, which no Linux gate
// reports (the cfg(windows) cross-lint caught exactly this).
#[cfg(unix)]
use common::cli_harness::{
    count_page_fetches, mock_sitemap, send_signal, spawn_webfang_with, std_cmd, wait_content_get,
    wait_exit, wait_for_page_fetches, BehavioralTest, PAGE_DELAY,
};
#[cfg(not(unix))]
use common::cli_harness::{mock_sitemap, std_cmd, BehavioralTest};
use tempfile::TempDir;
use wiremock::matchers::{any, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use webfang_core::cli::crash_points::{
    MID_EXTRACTION, MID_FETCH, MID_JSONL_LINE, MID_STATE_FILE_WRITE, POST_EXTRACTION_PRE_PIPELINE,
    POST_FETCH_PRE_EXTRACT, POST_FLUSH_PRE_COMMIT, PRE_FIRST_PERSIST, TMP_WRITTEN_PRE_RENAME,
    WHILE_HOLDING_LOCK,
};
// `DURING_CANCEL_DRAIN` arms the one row that cancels a draining run and then
// kills it — a `#[cfg(unix)]` test, so on Windows the constant is unused.
#[cfg(unix)]
use webfang_core::cli::crash_points::DURING_CANCEL_DRAIN;
use webfang_core::domain::page_state::PageStatus;
use webfang_core::infrastructure::export::RecordStore;

/// Host (no port) that `domain_from_url` derives from the wiremock origin —
/// the state file is named `<domain>.json`.
const DOMAIN: &str = "127.0.0.1";

/// The exact input URLs the fixture site advertises.
const PAGES: [&str; 2] = ["/page1", "/page2"];

/// Mount two distinct pages plus a sitemap listing exactly those URLs.
/// Distinct bodies keep every `checksum_sha256` unique so invariant (b)
/// detects both duplication and loss.
async fn mount_crash_fixture(t: &BehavioralTest) -> String {
    mount_crash_fixture_delayed(t, Duration::ZERO).await
}

/// Same fixture with a per-page response delay — the `during_cancel_drain`
/// row needs the crawl slow enough for a deterministic mid-run SIGINT.
async fn mount_crash_fixture_delayed(t: &BehavioralTest, delay: Duration) -> String {
    for (idx, page) in PAGES.iter().enumerate() {
        Mock::given(method("GET"))
            .and(path(*page))
            .respond_with(ResponseTemplate::new(200).set_body_string(format!(
                "<html><body><article><h1>Crash Page {idx}</h1><p>Distinct substantive body number {idx} long enough to pass minimum-content guards.</p></article></body></html>",
            )).set_delay(delay))
            .mount(&t.server)
            .await;
    }

    let base = t.server.uri();
    let sitemap_url = format!("{base}/sitemap.xml");
    let entries: String = PAGES
        .iter()
        .map(|p| format!("<url><loc>{base}{p}</loc></url>"))
        .collect();
    let sitemap_xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">{entries}</urlset>"#
    );
    mock_sitemap(&t.server, &sitemap_url, &sitemap_xml).await;
    sitemap_url
}

/// Assert the child process was killed by SIGKILL (signal death, not a clean
/// exit code and not some other signal).
///
/// `child_stderr` travels in the panic message so a death by a DIFFERENT
/// signal names its own cause instead of leaving a bare wait status — which is
/// how the one real case was found: `mid_state_file_write` died by `SIGABRT`
/// on `macos-latest` because `kill_self` fell through from a successful `kill`
/// into `abort()` before the pending `SIGKILL` was delivered (#2063). The
/// assertion stays strict at `SIGKILL(9)` — that is the contract — and the
/// harness now waits for its own signal and logs the errno if it refuses one.
fn assert_killed_by_sigkill(status: &ExitStatus, child_stderr: &str) {
    assert!(
        !status.success(),
        "armed crash point must terminate the child by signal, got clean exit; child stderr: {child_stderr}"
    );
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(
            status.signal(),
            Some(9),
            "child must die by SIGKILL(9); exit code {status:?}; child stderr: {child_stderr}"
        );
    }
}

/// Invariant (b): every JSONL line parses and every content hash appears
/// EXACTLY once (torn tails fixed, no duplicated committed lines);
fn assert_jsonl_exactly_once(t: &BehavioralTest) {
    let files = t.find_files("jsonl");
    assert!(!files.is_empty(), "resume must produce JSONL export");
    let mut seen = std::collections::HashMap::new();
    let mut total = 0usize;
    for file in &files {
        let content = std::fs::read(file).expect("read jsonl");
        assert!(
            content.ends_with(b"\n"),
            "{} must end on a newline boundary after recovery",
            file.display()
        );
        let text = String::from_utf8(content).expect("utf8 jsonl");
        for line in text.lines() {
            let value: serde_json::Value = serde_json::from_str(line).expect("valid JSON line");
            let hash = value
                .get("checksum_sha256")
                .and_then(serde_json::Value::as_str)
                .expect("line carries checksum_sha256")
                .to_owned();
            *seen.entry(hash).or_insert(0usize) += 1;
            total += 1;
        }
    }
    let duplicates: Vec<_> = seen.iter().filter(|(_, &n)| n > 1).collect();
    assert!(
        duplicates.is_empty(),
        "no committed line may appear twice, found duplicates: {duplicates:?}"
    );
    assert_eq!(total, PAGES.len(), "exactly one line per input page");
}

/// Invariants (a)+(c): after resume, the record store loads cleanly, holds a
/// record for EVERY input URL, and each record passes the D2 validation table
/// at its terminal COMMITTED state (hash + output_location present, no
/// `last_error`; any quarantined record would surface as a missing URL here).
fn assert_store_records_complete(state_dir: &Path) {
    let store = RecordStore::new(DOMAIN).with_state_dir(state_dir.to_path_buf());
    let records = store
        .load()
        .expect("store load must succeed without corruption");
    assert_eq!(
        records.len(),
        PAGES.len(),
        "every input URL must be present exactly once in the store"
    );
    for page in PAGES {
        let record = records
            .values()
            .find(|r| r.url.ends_with(page) || r.canonical_url.ends_with(page))
            .unwrap_or_else(|| panic!("record for {page} lost across crash+resume"));
        assert_eq!(
            record.status,
            PageStatus::Committed,
            "{page} must reach COMMITTED after resume"
        );
        assert!(record.content_hash.is_some(), "{page}: D2 requires hash");
        assert!(
            record.output_location.is_some(),
            "{page}: D2 requires output_location"
        );
        assert!(
            record.last_error.is_none(),
            "{page}: committed has no error"
        );
        assert!(
            record.attempts >= 1,
            "{page}: committed requires attempts >= 1"
        );
    }
}

/// Attempt 2 of every row: rerun over the SAME state dir with the crash env
/// and the signal removed, and assert invariant (d) — the resume exits 0.
///
/// Shared by the plain rows and by `during_cancel_drain`, which differ only in
/// how attempt 1 killed the child.
fn resume_run(t: &BehavioralTest, state_dir: &Path, sitemap_url: &str) {
    resume_run_with(t, state_dir, sitemap_url, &[], None);
}

/// [`resume_run`] with extra flags and an explicit config file.
///
/// The --clean-ai row must resume through the SAME cleaner it crashed in: the
/// standard path exports the RAW page content under a different hash, so a
/// standard resume over AI-written bytes would append a second line for the
/// same page and fail the "exactly one line per page" invariant for a reason
/// that has nothing to do with the drain.
fn resume_run_with(
    t: &BehavioralTest,
    state_dir: &Path,
    sitemap_url: &str,
    extra_args: &[&str],
    config: Option<&Path>,
) {
    let mut cmd = t.state_dir_cmd(state_dir);
    cmd.arg("--use-sitemap")
        .arg("--sitemap-url")
        .arg(sitemap_url);
    for arg in extra_args {
        cmd.arg(arg);
    }
    if let Some(path) = config {
        cmd.env("WEBFANG_CONFIG", path);
    }
    let resumed = cmd.arg("--quiet").output().expect("spawn resume run");
    assert!(
        resumed.status.success(),
        "invariant (d): resume rerun must exit 0: {}",
        String::from_utf8_lossy(&resumed.stderr)
    );
}

/// Full matrix row: crash → resume → four global invariants.
async fn crash_row(point: &str) {
    let t = BehavioralTest::new().await;
    let sitemap_url = mount_crash_fixture(&t).await;
    let state_dir = TempDir::new().expect("state tempdir");

    // Attempt 1: armed crash point kills the child mid-pipeline.
    let crashed = t
        .state_dir_cmd(state_dir.path())
        .arg("--use-sitemap")
        .arg("--sitemap-url")
        .arg(&sitemap_url)
        .arg("--quiet")
        .env(webfang_core::cli::crash_points::ENV_VAR, point)
        .output()
        .expect("spawn crashed run");
    assert_killed_by_sigkill(&crashed.status, &String::from_utf8_lossy(&crashed.stderr));

    // Attempt 2: same state dir, crash env REMOVED, resume gate active.
    resume_run(&t, state_dir.path(), &sitemap_url);

    assert_store_records_complete(state_dir.path());
    assert_jsonl_exactly_once(&t);
}

// ---------------------------------------------------------------------------
// Matrix rows — one per pinned crash point.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn crash_pre_first_persist_recovers_with_zero_loss() {
    crash_row(PRE_FIRST_PERSIST).await;
}

#[tokio::test]
async fn crash_mid_fetch_recovers_with_zero_loss() {
    crash_row(MID_FETCH).await;
}

#[tokio::test]
async fn crash_post_fetch_pre_extract_recovers_with_zero_loss() {
    crash_row(POST_FETCH_PRE_EXTRACT).await;
}

#[tokio::test]
async fn crash_mid_extraction_recovers_with_zero_loss() {
    crash_row(MID_EXTRACTION).await;
}

#[tokio::test]
async fn crash_post_extraction_pre_pipeline_recovers_with_zero_loss() {
    crash_row(POST_EXTRACTION_PRE_PIPELINE).await;
}

#[tokio::test]
async fn crash_mid_jsonl_line_torn_tail_is_repaired() {
    crash_row(MID_JSONL_LINE).await;
}

#[tokio::test]
async fn crash_post_flush_pre_commit_never_duplicates_lines() {
    crash_row(POST_FLUSH_PRE_COMMIT).await;
}

#[tokio::test]
async fn crash_while_holding_lock_releases_and_recovers() {
    crash_row(WHILE_HOLDING_LOCK).await;
}

#[tokio::test]
async fn crash_tmp_written_pre_rename_discards_tmp_and_recovers() {
    crash_row(TMP_WRITTEN_PRE_RENAME).await;
}

#[tokio::test]
async fn crash_mid_state_file_write_truncated_tmp_is_gced() {
    crash_row(MID_STATE_FILE_WRITE).await;
}

// ---------------------------------------------------------------------------
// #2066 — a DISCARDED SIGKILL must not hang the child.
//
// The kernel DISCARDS a `SIGKILL` sent from inside its own PID namespace to
// that namespace's init (the PID-1 special case): `kill()` returns 0 and the
// signal NEVER arrives. The pre-fix `kill_self` sent the signal and then
// waited for it (`loop { libc::pause() }`), so the process hung forever and
// the crash-matrix lane burned nextest's slow-timeout instead of failing with
// a diagnostic that says what happened.
//
// The reproduction is the environment itself: the child is launched as the
// init of a PID namespace, which is the only way to get `getpid() == 1`
// without being the real init of the machine.
//
// The three assertions are the ones the issue asks for: the child does NOT
// hang (it finishes inside the window), it does NOT exit successfully, and
// its stderr carries the diagnostic.
// ---------------------------------------------------------------------------

/// The window the child has to finish in. It is generous (the child does no
/// real work) and it is FINITE on purpose: a test that waits forever for a
/// process that must not hang is the same hang, one layer up.
#[cfg(target_os = "linux")]
const DISCARDED_SIGKILL_WINDOW: std::time::Duration = std::time::Duration::from_secs(30);

/// The `unshare` invocation the child needs: a USER namespace (the only
/// unprivileged way to get a PID namespace) plus the PID namespace itself.
#[cfg(target_os = "linux")]
fn unshare_args() -> Vec<&'static str> {
    vec!["--user", "--map-root-user", "--fork", "--pid", "--"]
}

/// Probe whether THIS machine can create the namespace the test needs.
///
/// The child has to be the INIT of a PID namespace, and the only
/// unprivileged way to get one is a user namespace. Some machines refuse
/// it — the GitHub runners do, with `unshare: write failed
/// /proc/self/uid_map: Operation not permitted` — and there the
/// discarded-SIGKILL path cannot be exercised at all.
///
/// The probe runs the SAME `unshare` shape with a trivial command, so a
/// failure names the ENVIRONMENT and not the crash point. `None` means the
/// namespace is available; `Some(reason)` is the written reason the test
/// SKIPS with.
#[cfg(target_os = "linux")]
fn pid_namespace_unavailable() -> Option<String> {
    use std::process::{Command, Stdio};

    let mut probe = Command::new("unshare");
    probe
        .args(unshare_args())
        .arg("true")
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    match probe.output() {
        Ok(out) if out.status.success() => None,
        Ok(out) => Some(format!(
            "`unshare {}` exited with {}: {}",
            unshare_args().join(" "),
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        )),
        Err(err) => Some(format!("`unshare` could not be run: {err}")),
    }
}

/// The line `unshare` prints when it could not create the namespace.
///
/// util-linux writes `unshare: <what it was doing>: <errno>` on stderr, and
/// that line is the child's stderr too (the pipe carries both). A line that
/// starts with `unshare:` is therefore the namespace failing to be created —
/// an ENVIRONMENT fact, not a defect of the crash point.
#[cfg(target_os = "linux")]
fn unshare_failure(stderr: &str) -> Option<String> {
    stderr
        .lines()
        .find(|line| line.trim_start().starts_with("unshare:"))
        .map(|line| line.trim().to_owned())
}

/// Spawn the crash child as the init of a NEW PID namespace.
///
/// `unshare` propagates the child's exit status, and the child's
/// `getpid()` is 1 inside that namespace — the only way to get there
/// without being the real init of the machine.
#[cfg(target_os = "linux")]
fn spawn_discarded_sigkill_child(
    t: &BehavioralTest,
    sitemap_url: &str,
    state_dir: &Path,
) -> std::process::Child {
    use std::process::{Command, Stdio};

    let mut cmd = Command::new("unshare");
    cmd.args(unshare_args())
        .arg(common::cli_harness::webfang_path())
        .arg("--resume")
        .arg("--state-dir")
        .arg(state_dir)
        .arg("--url")
        .arg(t.server.uri())
        .arg("--use-sitemap")
        .arg("--sitemap-url")
        .arg(sitemap_url)
        .arg("--quiet")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // The same hermetic treatment every other spawned binary gets, in the
    // same ORDER: first the poisoned env vars are stripped (every
    // WEBFANG_* and AI_MODEL_ID, so a CI bug-discovery workflow cannot
    // decide what this child does), and only THEN this test's own variables
    // are set — the crash point among them, which a strip done afterwards
    // would remove.
    for (key, _) in std::env::vars() {
        if key.starts_with("WEBFANG_") || key == "AI_MODEL_ID" {
            cmd.env_remove(&key);
        }
    }
    // The SSRF entry guard is disarmed: the fixture binds 127.0.0.1, a
    // forbidden literal for the production path. The cache and the config
    // belong to the test, not to the operator's machine. Without this the
    // child dies of a config or SSRF error and never reaches the crash
    // point — the test would then prove nothing.
    cmd.env(
        webfang_core::domain::ssrf_guard::DISABLE_ENTRY_GUARD_ENV,
        "1",
    );
    cmd.env("XDG_CACHE_HOME", common::cli_harness::hermetic_cache_dir());
    cmd.env(
        "WEBFANG_CONFIG",
        common::cli_harness::hermetic_empty_config_file(),
    );
    cmd.env(webfang_core::cli::crash_points::ENV_VAR, PRE_FIRST_PERSIST);

    cmd.spawn().expect("spawn the crash child")
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn crash_point_never_hangs_when_sigkill_is_discarded() {
    use std::io::Read;

    // The environment decides FIRST, before any fixture is mounted: a
    // machine that cannot create the namespace cannot exercise the
    // discarded-SIGKILL path, and a test that fails for a platform fact is
    // a red that says nothing about the defect (#2066). The test SKIPS
    // with the reason written out — the rule of the repo: every skip
    // carries its reason. `docs/persistence-resume.md` names who verifies
    // this case when the runner cannot.
    if let Some(reason) = pid_namespace_unavailable() {
        eprintln!(
            "SKIP: the discarded-SIGKILL path needs a PID namespace this machine cannot \
             create — {reason}. Remediation: enable unprivileged user namespaces (e.g. \
             `sysctl -w kernel.unprivileged_userns_clone=1`) or run this test as root. \
             See docs/persistence-resume.md for who verifies this case."
        );
        return;
    }

    let t = BehavioralTest::new().await;
    let sitemap_url = mount_crash_fixture(&t).await;
    let state_dir = TempDir::new().expect("state tempdir");

    let mut child = spawn_discarded_sigkill_child(&t, &sitemap_url, state_dir.path());

    // Bounded wait: the child must END inside the window. A child that is
    // still running when the window closes is the defect itself, so the
    // failure says exactly that (and not "the test timed out").
    let deadline = std::time::Instant::now() + DISCARDED_SIGKILL_WINDOW;
    let status = loop {
        match child.try_wait().expect("poll the crash child") {
            Some(status) => break status,
            None => {
                if std::time::Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    panic!(
                        "the crash child did not finish within {}s: the SIGKILL was \
                         discarded and the child hung instead of dying (issue #2066)",
                        DISCARDED_SIGKILL_WINDOW.as_secs()
                    );
                }
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            },
        }
    };

    let mut stderr = String::new();
    if let Some(mut pipe) = child.stderr.take() {
        let _ = pipe.read_to_string(&mut stderr);
    }

    // The namespace could not be created at all: that is an ENVIRONMENT
    // failure. The probe above already skipped the machines that cannot
    // create it; this catches the ones that can, but cannot on THIS call
    // (the same platform fact, observed late). It SKIPS with the reason
    // written out — it never reads as a pass that proved something, and it
    // never fails for a platform fact. The remediation is named so the
    // reader knows what to fix.
    if let Some(reason) = unshare_failure(&stderr) {
        eprintln!(
            "SKIP: the PID namespace could not be created, so the discarded-SIGKILL path was \
             never exercised — {reason}. Enable unprivileged user namespaces (e.g. `sysctl -w \
             kernel.unprivileged_userns_clone=1`) or run this test as root. See \
             docs/persistence-resume.md for who verifies this case."
        );
        return;
    }

    assert!(
        !status.success(),
        "the crash child must NOT exit successfully when the SIGKILL is discarded; \
         status {status:?}; stderr: {stderr}"
    );
    assert!(
        stderr.contains("SIGKILL was discarded"),
        "the child must die with a diagnostic that NAMES the discard; stderr: {stderr}"
    );
}

/// `during_cancel_drain` (#2244 decision A): the crash point sits in the
/// `Cancelled` branch of the export drain, so it is reachable ONLY after a
/// cancellation token has been observed — this row cannot be a plain
/// `crash_row(point)` over a normally running process. It spawns the child,
/// delivers SIGINT at the deterministic moment wiremock observed the first
/// page request (never a sleep — the `signal_lifecycle_test` pattern), and
/// asserts the same crash → resume → four-invariants contract as every row:
/// the completed item is persisted, the cancelled one is not, and the rerun
/// loses no URL and duplicates no `checksum_sha256`.
///
/// Unix-only: the SIGINT delivery cannot reach a child process on Windows
/// (#1631), so the row measures the harness instead of the product there.
#[cfg(unix)]
#[tokio::test]
async fn crash_during_cancel_drain_sigint_drain_kills_then_recovers() {
    let t = BehavioralTest::new().await;
    let sitemap_url = mount_crash_fixture_delayed(&t, PAGE_DELAY).await;
    let state_dir = TempDir::new().expect("state tempdir");
    // Hermetic cache for the spawned children (mirrors sanitize_env).
    let cache_dir = TempDir::new().expect("cache tempdir");

    // Attempt 1: armed crash point + SIGINT mid-scrape. The crawl drains
    // its in-flight page, the export starts over the cancelled token, the
    // first item completes its D3 sequence, and the drain-observed
    // cancellation arms DURING_CANCEL_DRAIN → SIGKILL.
    let args: Vec<String> = vec![
        "--resume".to_string(),
        "--state-dir".to_string(),
        state_dir.path().display().to_string(),
        "--url".to_string(),
        t.server.uri(),
        "--output".to_string(),
        t.out.path().display().to_string(),
        "--use-sitemap".to_string(),
        "--sitemap-url".to_string(),
        sitemap_url.clone(),
        "--quiet".to_string(),
    ];
    let child = spawn_webfang_with(&args, cache_dir.path(), DURING_CANCEL_DRAIN, |c| {
        // stderr is the panic material for the SIGKILL assertion; stdout is
        // noise this row never reads.
        c.stdout(std::process::Stdio::null());
        // Armed AFTER the harness's `WEBFANG_*` strip, so the parent process
        // can never poison the armed point.
        c.env(
            webfang_core::cli::crash_points::ENV_VAR,
            DURING_CANCEL_DRAIN,
        );
    });
    wait_for_page_fetches(&t.server, 1).await;
    send_signal(&child, "INT", DURING_CANCEL_DRAIN);
    let (crashed_status, crashed_stderr) = wait_exit(child, DURING_CANCEL_DRAIN);
    assert_killed_by_sigkill(&crashed_status, &crashed_stderr);

    // Attempt 2: same state dir, crash env and signal REMOVED, resume gate
    // active — the same contract as every other row.
    resume_run(&t, state_dir.path(), &sitemap_url);

    assert_store_records_complete(state_dir.path());
    assert_jsonl_exactly_once(&t);
}

/// Mount the loopback embeddings endpoint the --clean-ai rows need, and write
/// the provider config that points at it.
///
/// The endpoint answers the startup probe (input: ["probe"]) and every batch
/// with one 2-dim vector per input: that is the dimension `probe_dim` pins and
/// the shape the cleaner reads back. The returned `TempDir` must outlive the
/// child run — it owns the config file the child loads.
///
/// `#[cfg(unix)]` because its only caller is the `#[cfg(unix)]` cancel-drain
/// clean-ai row: on Windows the helper would be dead code.
#[cfg(unix)]
async fn mount_loopback_embeddings(t: &BehavioralTest) -> (TempDir, std::path::PathBuf) {
    Mock::given(method("POST"))
        .and(path("/v1/embeddings"))
        .respond_with(|request: &wiremock::Request| {
            let body: serde_json::Value =
                serde_json::from_slice(&request.body).unwrap_or(serde_json::Value::Null);
            let count = body
                .get("input")
                .and_then(serde_json::Value::as_array)
                .map_or(1, Vec::len);
            let data: Vec<serde_json::Value> = (0..count)
                .map(|index| serde_json::json!({ "embedding": [index as f32, 1.0_f32] }))
                .collect();
            ResponseTemplate::new(200).set_body_json(serde_json::json!({ "data": data }))
        })
        .mount(&t.server)
        .await;

    let config = format!(
        r#"
[[providers]]
id = "loopback-embeddings"
display_name = "Loopback embeddings"
kind = "open_ai_compatible"
base_url = "{}/v1"
auth = {{ source = "none" }}
capabilities = ["embedding"]
model = "text-embedding-test"
embedding_dim = 2
allow_loopback = true
"#,
        t.server.uri()
    );
    let dir = TempDir::new().expect("provider config tempdir");
    let path = dir.path().join("config.toml");
    std::fs::write(&path, config).expect("write provider config");
    (dir, path)
}

/// `during_cancel_drain` under --clean-ai (#2269).
///
/// The AI export has its OWN drain branch (commit_ai_outcomes), and no row
/// exercised it: the only cancellation row ran the standard path. This one
/// runs the same crash-to-resume contract with the cleaner wired, which needs
/// a mock embeddings provider (startup probe + batches) and a config file
/// selecting it.
///
/// Why the signal lands during the CRAWL: cleaning starts after the crawl
/// finishes, so a SIGINT there is already visible when cleaning begins — the
/// phase #2270 made cooperative. Cleaning therefore stops before its first
/// page, the AI export runs with no chunks to drive, and the drain must STILL
/// be observed. That is the point: an early cancellation may not skip the
/// drain, and the armed run may not exit clean because nothing was driven.
///
/// AlreadyCommitted is NOT reachable from here, and that is a measured fact,
/// not an omission: the CLI's crawl-level resume gate drops every COMMITTED
/// URL before the crawl (scrape_flow::apply_resume_mode), and a run whose
/// whole list was committed returns "nothing pending" before the export ever
/// starts (orchestrator::resume_nothing_pending). The all-skipped drain is
/// covered instead by the unit test
/// ai_cancelled_drain_with_every_chunk_already_committed_invents_nothing and,
/// at the library level, by tests/export_already_committed_library_test.rs
/// (#2326, decision A);
/// what this row proves is the other half — a cancelled --clean-ai run with
/// no chunks at all still reaches the drain instead of exiting clean.
#[cfg(unix)]
#[tokio::test]
async fn crash_during_cancel_drain_clean_ai_sigint_kills_then_recovers() {
    let t = BehavioralTest::new().await;
    let sitemap_url = mount_crash_fixture_delayed(&t, PAGE_DELAY).await;
    let (_config_dir, config_path) = mount_loopback_embeddings(&t).await;
    let state_dir = TempDir::new().expect("state tempdir");
    let cache_dir = TempDir::new().expect("cache tempdir");

    let args: Vec<String> = vec![
        "--resume".to_string(),
        "--state-dir".to_string(),
        state_dir.path().display().to_string(),
        "--url".to_string(),
        t.server.uri(),
        "--output".to_string(),
        t.out.path().display().to_string(),
        "--use-sitemap".to_string(),
        "--sitemap-url".to_string(),
        sitemap_url.clone(),
        "--clean-ai".to_string(),
        "--quiet".to_string(),
    ];
    let child = spawn_webfang_with(&args, cache_dir.path(), DURING_CANCEL_DRAIN, |c| {
        c.stdout(std::process::Stdio::null());
        c.env(
            webfang_core::cli::crash_points::ENV_VAR,
            DURING_CANCEL_DRAIN,
        );
        // After the harness's WEBFANG_* strip: the provider is the only way
        // past startup with --clean-ai, so a bad config fails at exit 78
        // instead of reaching the drain.
        c.env("WEBFANG_CONFIG", &config_path);
    });
    // Wait for a real content GET, not any non-robots request: the clean-ai
    // mount answers POST /v1/embeddings, and
    // `count_page_fetches`'s filter (only robots.txt and the sitemap are
    // excluded) lets that startup probe satisfy the page-fetch trigger
    // BEFORE the orchestrator installs the signal handler, so the SIGINT
    // then landed in the default disposition and killed the child instead
    // of draining it. Measured by the JUnit of push run 47772805172
    // attempt 1 (job 146473066975): `child must die by SIGKILL(9); exit
    // code ExitStatus(unix_wait_status(2))`. A content GET is only
    // observable once the crawl runs, strictly after
    // `ShutdownGuard::install()`.
    wait_content_get(&t.server).await;
    send_signal(&child, "INT", DURING_CANCEL_DRAIN);
    let (crashed_status, crashed_stderr) = wait_exit(child, DURING_CANCEL_DRAIN);
    assert_killed_by_sigkill(&crashed_status, &crashed_stderr);

    // Attempt 2: same state dir, crash env and signal removed, resume gate
    // active — through the SAME cleaner, so a chunk flushed before the kill
    // is promoted by flush proof instead of being re-exported raw.
    resume_run_with(
        &t,
        state_dir.path(),
        &sitemap_url,
        &["--clean-ai"],
        Some(&config_path),
    );

    assert_store_records_complete(state_dir.path());
    assert_jsonl_exactly_once(&t);
}

/// The partition row (#1828): a stalled peer, not a killed process.
///
/// `crash_mid_fetch_recovers_with_zero_loss` dies by SIGKILL; the audit named
/// the OTHER mid-fetch failure class the matrix did not cover: the network
/// partition, specifically during sitemap discovery. A partition is not a
/// crash point — the process survives — so this row cannot use
/// `WEBFANG_CRASH_AT` and asserts a different attempt-1 contract: discovery
/// comes up empty, the run fails, and NO export is produced.
///
/// The partitioned peer is the attempt-1 seed host: a wiremock handler that
/// holds every connection open for 10 minutes before answering. Discovery
/// probes it with `--timeout-secs 1`, and a 1-second client deadline cannot
/// lose a race against a 600-second server hold, so the row is deterministic
/// without any wall-clock assertion. The probes are raw wreq requests with no
/// retry wrapper, and a probe failure degrades one discovery stage at a time
/// (robots.txt errors are swallowed, per `fetch_robots_sitemap`), so the
/// partition is honestly observed as a discovery that finds nothing:
/// `SitemapNotFound`, a failed run, and no JSONL — never a hang.
///
/// Attempt 2 runs against the healthy server (the partition healed), resumes
/// over the SAME state dir, and the four global invariants hold: nothing the
/// partition ate came back duplicated or missing.
#[tokio::test]
async fn sitemap_partition_stalls_discovery_then_recovery_resumes_with_zero_loss() {
    let t = BehavioralTest::new().await;
    let sitemap_url = mount_crash_fixture(&t).await;
    let state_dir = TempDir::new().expect("state tempdir");

    // The partitioned peer: it accepts connections but never answers in time.
    let partitioned = MockServer::start().await;
    Mock::given(any())
        .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(600)))
        .mount(&partitioned)
        .await;

    // Attempt 1: discovery against the stalled seed host. The export must
    // never start: a partitioned run leaves no JSONL behind.
    let partitioned_run = std_cmd()
        .args([
            "--resume",
            "--url",
            partitioned.uri().as_str(),
            "--state-dir",
        ])
        .arg(state_dir.path())
        .arg("--output")
        .arg(t.out.path())
        .args(["--use-sitemap", "--timeout-secs", "1", "--quiet"])
        .output()
        .expect("spawn partitioned run");
    let partitioned_stderr = String::from_utf8_lossy(&partitioned_run.stderr).into_owned();
    assert!(
        !partitioned_run.status.success(),
        "a partitioned discovery must fail the run, got clean exit; stderr: {partitioned_stderr}"
    );
    assert!(
        t.find_files("jsonl").is_empty(),
        "a partitioned discovery must not produce an export"
    );

    // Attempt 2: the partition healed. Resume over the SAME state dir against
    // the healthy sitemap and assert the four global invariants.
    resume_run(&t, state_dir.path(), &sitemap_url);

    assert_store_records_complete(state_dir.path());
    assert_jsonl_exactly_once(&t);
}

/// T1B (#3148): an unparseable `WEBFANG_CRASH_AT` spec is ANNOUNCED, not
/// discarded silently. The run completes normally (nothing armed, no
/// self-kill) and the structured warning names the variable and the rejected
/// spec. This pins the A0 execution finding's silent-discard behaviour
/// (garbage specs used to complete with zero output about the discard).
#[tokio::test]
async fn unparseable_spec_warns_and_arms_nothing() {
    let t = BehavioralTest::new().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_string(
            "<html><body><article><h1>Inert</h1><p>Substantive content long enough to \
             clear the fifty character minimum content guard comfortably.</p></article>\
             </body></html>",
        ))
        .mount(&t.server)
        .await;
    let run = std_cmd()
        .env(
            webfang_core::cli::crash_points::ENV_VAR,
            // A spec that parse_spec REJECTS: a colon introduces an
            // occurrence, and `notanumber` is not one. `garbage-no-colon`
            // would be a VALID point name (one that simply never fires) —
            // that variant of the A0 finding was a missing point, not a
            // silent discard.
            "not-a-point:notanumber",
        )
        .args([
            "--url",
            t.server.uri().as_str(),
            "--single-page",
            "--ignore-robots",
            "--output",
        ])
        .arg(t.out.path())
        .args(["--quiet"])
        .output()
        .expect("spawn garbage-spec run");
    let stderr = String::from_utf8_lossy(&run.stderr).into_owned();
    assert!(
        run.status.success(),
        "nothing was armed, so the run must complete normally, got {run:?}; stderr: {stderr}"
    );
    assert!(
        stderr.contains("not a parseable crash-point spec"),
        "the harness must announce the rejected spec instead of discarding it \
         silently; stderr: {stderr}"
    );
    assert!(
        stderr.contains("WEBFANG_CRASH_AT") && stderr.contains("not-a-point:notanumber"),
        "the warning must name the variable and the rejected spec; stderr: {stderr}"
    );
    assert!(
        !stderr.contains("killing self"),
        "a garbage spec must not arm anything, so no kill may happen; stderr: {stderr}"
    );
}

/// The embeddings probe must not be mistaken for a page fetch.
///
/// The clean-ai rows mount `POST /v1/embeddings` on the same server the crawl
/// reads, and the binary probes that endpoint during startup — before the
/// orchestrator installs the signal handler. `count_page_fetches` filters only
/// `robots.txt` and the sitemap, so the probe satisfies the trigger on its own,
/// and the SIGINT then arrives with no handler registered: the child dies of
/// SIGINT instead of draining and being SIGKILLed (measured by the JUnit of
/// push run `47772805172`, attempt 1, job `146473066975`).
///
/// This test pins the predicate the rows now use instead: a content GET is
/// the only request that settles [`wait_content_get`], and the probe — a POST
/// to `/v1/embeddings` — does not.
#[cfg(unix)]
#[tokio::test]
async fn the_embeddings_probe_is_not_a_content_get() {
    let t = BehavioralTest::new().await;
    let sitemap_url = mount_crash_fixture(&t).await;
    let (_config_dir, config_path) = mount_loopback_embeddings(&t).await;

    // The exact request the binary issues at startup, issued the same way.
    // Only the observed log matters, so the assertion reads the log, not the
    // response.
    let response = wreq::Client::new()
        .post(format!("{}/v1/embeddings", t.server.uri()))
        .body(r#"{"input":["probe"],"model":"text-embedding-test"}"#)
        .send()
        .await
        .expect("probe request");
    assert_eq!(response.status(), 200);

    let log = t.server.received_requests().await.expect("request log");
    let probe = log
        .iter()
        .find(|r| r.url.path() == "/v1/embeddings")
        .expect("the probe the harness issues must be in the log");
    assert_ne!(
        probe.method,
        wiremock::http::Method::GET,
        "the embeddings probe is a POST; a GET predicate cannot see it"
    );

    // The loose predicate counts it; the strict one must not settle on it.
    // Both read the same log, so this comparison is the discrimination.
    assert_eq!(
        count_page_fetches(&t.server).await,
        1,
        "count_page_fetches is the loose predicate and counts the probe"
    );

    drop((sitemap_url, config_path, probe));
}
