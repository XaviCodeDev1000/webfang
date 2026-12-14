//! Shared CLI behavioral test harness for the `webfang` binary.
//!
//! `#![allow(dead_code, unused_imports)]`: this file is included via `#[path]`
//! from fifteen separate test crates, each of which uses a different subset of
//! the helpers. Items (and the re-exports below) unused by a given crate would
//! otherwise trip `-D warnings`; gating them here is intentional — the same
//! two lints the `common` module already gates for the crates that reach this
//! file through `common/mod.rs`.
#![allow(dead_code, unused_imports)]
//!
//! Centralized helpers used by the `webfang_core` test binaries that include
//! this file, so the `webfang_path()` resolver, the `BehavioralTest`
//! mock-server/temp-dir harness, and the output-redaction helpers live in
//! exactly one place.
//!
//!
//! Include this file from a test crate via:
//!
//! ```ignore
//! #[path = "../common/cli_harness.rs"]
//! mod common;
//! pub use crate::common::{cmd, redact_nondeterministic, webfang_path, BehavioralTest};
//! ```

use assert_cmd::Command;
use insta::assert_snapshot;
use std::path::Path;

/// A fake REMOTE embeddings provider for the CLI's `--clean-ai` path.
///
/// The local ONNX stack is retired, so `--clean-ai` requires a
/// CONFIGURED REMOTE embedding provider (preflight #796) and `--export-format
/// vector` requires `--clean-ai`. The helper mounts that provider on the
/// test's own wiremock server and writes the config the binary reads, so a
/// test can exercise the vector export hermetically (#2666).
#[path = "embeddings.rs"]
pub mod embeddings;
use std::process::{Child, ExitStatus};
use std::time::{Duration, Instant};
use wiremock::http::Method;
use wiremock::matchers::{method, path as wm_path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Resolve the path to the `webfang` binary, building it on demand.
///
/// `webfang` is built by the `webfang_cli` crate (a workspace sibling),
/// so `assert_cmd::cargo_bin` cannot locate it from `webfang_core` tests
/// — `CARGO_BIN_EXE_webfang` is only set for the crate that owns the binary.
///
/// Hermeticity (#302): the binary is ALWAYS built with the EXACT feature set
/// active in the test crate — never reused on the sole basis of
/// `target/debug/webfang` existing. Features are derived individually via
/// `cfg!()` so the binary matches the test's own configuration.
pub(crate) fn webfang_path() -> std::path::PathBuf {
    // #1697: resolve ONCE per process. This function shells out to
    // `cargo build`, so without the cache every `cmd()` in a test process
    // re-invoked the compiler — cheap when it is a no-op, but the FIRST call
    // in a fresh target dir pays the whole build, inside whatever the caller
    // was timing. Measured on this change: cold 40.2 s (the test's own 20 s
    // budget, twice, then a 25 s pass), warm 0.319 s for the same test.
    static PATH: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    PATH.get_or_init(resolve_webfang_path).clone()
}

/// Resolve the RELEASE `webfang` binary, building it on demand (#3134).
///
/// The release-profile counterpart of [`webfang_path`]: same workspace
/// resolution, `release/` target directory, built with
/// `cargo build --release -p webfang_cli --bin webfang` when missing.
/// Cached once per process like the debug resolver.
pub(crate) fn webfang_release_path() -> std::path::PathBuf {
    static PATH: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    PATH.get_or_init(resolve_release_webfang_path).clone()
}

fn resolve_release_webfang_path() -> std::path::PathBuf {
    let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let workspace_root = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .expect("resolve workspace root")
        .to_path_buf();
    let target_dir = std::env::var("CARGO_TARGET_DIR")
        .map_or_else(|_| workspace_root.join("target"), std::path::PathBuf::from);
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

/// Collect every `.md` file under `dir` recursively (depth-first stack).
pub(crate) fn collect_md_files(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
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

fn resolve_webfang_path() -> std::path::PathBuf {
    if let Ok(p) = std::env::var("CARGO_BIN_EXE_webfang") {
        return std::path::PathBuf::from(p);
    }
    let manifest_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    // crates/webfang_core -> workspace root (two levels up)
    let workspace_root = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .expect("resolve workspace root");
    let mut built = if let Ok(target_dir) = std::env::var("CARGO_TARGET_DIR") {
        std::path::PathBuf::from(target_dir)
            .join("debug")
            .join("webfang")
    } else {
        workspace_root.join("target").join("debug").join("webfang")
    };
    if cfg!(windows) {
        built.set_extension("exe");
    }
    // #2331: a runner that already built the binary for this run declares it
    // through `webfang_test_utils::PREBUILT_BIN_ENV`. Trusting it removes the
    // `cargo build` from every test process: in `test-crossplatform` eight
    // processes serialised on cargo's build lock, and the build inside a test
    // was charged to that test's own wall-clock contract. Local runs leave the
    // variable unset and keep the hermetic on-demand build below.
    if std::env::var(webfang_test_utils::PREBUILT_BIN_ENV)
        .ok()
        .as_deref()
        == Some("1")
    {
        assert!(
            built.is_file(),
            "{}=1 declares a pre-built binary, but {} does not exist",
            webfang_test_utils::PREBUILT_BIN_ENV,
            built.display()
        );
        return built;
    }
    let cargo = option_env!("CARGO").unwrap_or("cargo");
    let mut build_args = vec!["build", "-p", "webfang_cli", "--bin", "webfang", "--quiet"];
    // Derive the exact feature set from the test crate's active features.
    // Each `cfg!()` is a compile-time constant — zero runtime cost.
    //
    // #1813 T4: the `images` / `documents` arms are GONE. Those markers are
    // deleted from `webfang_core` and `webfang_cli`, so forwarding them here
    // would make every behavioral test abort with cargo's "none of the
    // selected packages contains these features". They gated nothing reachable
    // from the binary — only a `pub` MIME helper with no callers — so the
    // child build compiles the same code with and without them. Note this list
    // is NOT the crate's whole feature set, and no `--no-default-features` is
    // passed: the child always builds on top of `webfang_cli`'s defaults.
    //
    // The `ai` arm is GONE too, and for a stronger reason
    // than the two above. The `ai` feature gated the whole local-ONNX stack
    // (`webfang_ai` + `ort` + `hf-hub`), and the src side of this branch is
    // fully de-gated: the semantic cleaner runs over the remote
    // `EmbeddingPort` in every configuration. Forwarding `ai` would make the
    // child build depend on a feature the manifests are about to lose, and
    // the test binary would then be the only thing keeping a dead
    // configuration alive. The binary under test is therefore built WITHOUT
    // `ai` — the same configuration a user gets.
    let mut active_features = Vec::new();
    if cfg!(feature = "adaptive-selectors") {
        active_features.push("adaptive-selectors");
    }
    if cfg!(feature = "mcp") {
        active_features.push("mcp");
    }
    if cfg!(feature = "persistence") {
        active_features.push("persistence");
    }
    if cfg!(feature = "console") {
        active_features.push("console");
    }
    if cfg!(feature = "dev-tracing") {
        active_features.push("dev-tracing");
    }
    // #2264: the Chromium E2E (`non2xx_browser_page_is_honest_error_exit_69`)
    // only compiles under this feature and needs the real CDP downloader in
    // the binary. Without this arm the runner pre-build (which mirrors this
    // derivation) lacked the feature, and the E2E's own private build raced a
    // divergent fingerprint inside its wall clock. The pre-build specs in
    // .github/workflows/ci.yml (test-full and flake-detection) must carry
    // `chromium` exactly when this arm can fire.
    if cfg!(feature = "chromium") {
        active_features.push("chromium");
    }
    // T1B (#3148): the crash-injection harness compiles only behind its
    // feature, so the child must match the test's own state exactly: the
    // crash matrix needs a mechanism-carrying child, the inertness contract
    // an inert one. Mirrors the `chromium` arm above — the runner pre-build
    // specs that mirror this derivation must carry `crash-injection` exactly
    // when the matrix can run.
    if cfg!(feature = "crash-injection") {
        active_features.push("crash-injection");
    }
    let features_arg;
    if !active_features.is_empty() {
        features_arg = active_features.join(",");
        build_args.push("--features");
        build_args.push(&features_arg);
    }
    let build_started = std::time::Instant::now();
    let output = std::process::Command::new(cargo)
        .args(&build_args)
        .output()
        .expect("spawn cargo to build webfang");
    assert!(
        output.status.success(),
        "cargo build --bin webfang failed after {:?}; stderr:\n{}",
        build_started.elapsed(),
        String::from_utf8_lossy(&output.stderr)
    );
    built
}

/// Shared binary command builder for tests that don't need a mock server.
///
/// The hermetic env contract is applied on the std layer and wrapped with
/// `Command::from_std`: ONE sanitized builder feeds both this assert_cmd
/// path and the budget machinery (`std_cmd`), so the two spawn surfaces
/// cannot drift — the cost of drift here was already paid once by the
/// duplicated redaction chain (#1649).
pub(crate) fn cmd() -> Command {
    Command::from_std(std_cmd())
}

/// Wall-clock budget for one spawned-binary attempt whose real latency is
/// milliseconds and whose failure mode is a hang (#1697).
///
/// 20 s (~6x the healthy run) proved too narrow to absorb a loaded runner:
/// on run 40407265924 (2026-10-26) BOTH internal attempts of
/// `batch_empty_stdin_exits_64` overran and the nextest retry pass converted
/// into a red FLKY-FL (#2331). 60 s widened the two-attempt window to ~120 s
/// while staying under the per-attempt ceilings a killed overrun must sit
/// inside — the `default` profile's 180 s and the `ci` profile's 240 s — so a
/// genuinely stuck attempt is still abandoned far before nextest's
/// `terminate-after`.
///
/// Then the #2658 backlog multiplied this budget's users by ~20 without
/// re-asking whether it still fit them, and the answer on the `windows-latest`
/// lane is no. Measured on that runner against an idle Linux box, inside the
/// window where the trybuild `compile_fail_cases_fail_to_compile` build
/// compiles this crate plus BoringSSL for ~10 minutes:
///
/// - the same test ran 318 x SLOWER (`orphan_threshold_warning_...`: 0.181 s
///   Linux -> 57.664 s Windows), 108 x (`row3_rfc1918_172_16`: 0.796 ->
///   85.976 s) and 105 x (`the_retired_shim_env_vars_are_ignored`);
/// - an audit of the whole migrated surface found 96 tests that spawn the
///   binary, 72 of them above 0.6 s locally — at those ratios every one of
///   them clears 60 s inside the window;
/// - two of them actually went red: `ssrf_rfc1918_e2e_test::row2` and
///   `batch_delay_pacing::batch_delay_ms_paces_across_urls_at_default_burst`,
///   both with the harness's own signature (attempt killed at its budget,
///   retry passing in seconds once the window closed).
///
/// So the budget is now PLATFORM-SCOPED rather than per-test: the load window
/// is a property of the `windows-latest` lane, not of any individual test, and
/// 72 per-test constants would be churn that rots with the next test added.
/// On that host the ceiling is 240 s — ~3x the slowest healthy latency ever
/// measured there (85.976 s), and still inside the `ci` profile's per-attempt
/// ceiling once the matching nextest override in `.config/nextest.toml` raises
/// it. Everywhere else it stays 60 s, where it is calibrated and precise: a
/// genuine hang there is still abandoned in ~120 s.
///
/// What this does NOT do is bound hangs less strictly on Windows by accident:
/// a real regression hangs with no ceiling at all, so it still fails naming
/// the latencies the harness MEASURED. What changes is only how much LOAD a
/// healthy child may absorb before the budget calls it a hang.
pub(crate) const SPAWN_LATENCY_BUDGET: Duration = if cfg!(target_os = "windows") {
    Duration::from_secs(240)
} else {
    Duration::from_secs(60)
};

/// #1697: run a spawned-binary assertion under a wall-clock budget THIS
/// harness enforces, retrying once before it declares failure.
///
/// `assert_cmd`'s `.timeout()` is not a bound a test process can rely on: on
/// `windows-latest` `batch_empty_file_exits_64` set it to 5 s and the test
/// still ran until nextest killed it at 180 s. With `--retries 2`, that cost
/// the first attempt the whole `terminate-after` and then passed in 3 s —
/// which is why one flaky test consumed 26% of the `Integration tests` step's
/// wall clock while reporting itself as a plain FLAKY.
///
/// The assertion runs on a worker thread and the caller waits with
/// `recv_timeout`. When the budget fires, the harness KILLS the spawned child
/// and joins the worker (#2387): the original shape abandoned the thread, the
/// thread stayed blocked on the child, and nextest flagged the test as LEAK.
/// One retry, then a panic carrying BOTH measured latencies — a real
/// regression overruns every attempt and so still fails, with the numbers
/// that say by how much.
///
/// The retry loop itself lives in [`run_under_budget`], so the budget property
/// can be asserted on the waits THIS harness measured rather than on a caller's
/// wall clock — see [`SpawnOutcome`] (#2063).
pub(crate) fn assert_spawn_within<F>(budget: Duration, what: &str, attempt: F)
where
    F: Fn(&BudgetChild) -> Result<(), String> + Send + Sync + 'static,
{
    assert_spawn_within_output(budget, what, attempt);
}

/// [`assert_spawn_within`], handing the attempt's own value back to the
/// caller.
///
/// The value is what makes the attempt OBSERVABLE: an attempt that spawns the
/// binary returns its [`std::process::Output`], and the caller asserts on the
/// exit code and the captured stderr — outside the budgeted closure.
///
/// It has to be outside. A closure that asserts on the output of a child the
/// budget already KILLED asserts on the output of a dead process, and a
/// snapshot taken from it writes a `.snap.new` no run ever produced. That is
/// the exact shape of the windows-latest flake this machinery exists to
/// remove (#2658): `assert_cmd`'s raw `.timeout()` killed the child, the
/// capture came back EMPTY, and the assert blamed the env var for it.
///
/// A budget that fires NEVER hands a value back: the attempt is abandoned
/// and the caller gets the budget's own diagnosis — the measured latencies,
/// not an empty stderr.
pub(crate) fn assert_spawn_within_output<T, F>(budget: Duration, what: &str, attempt: F) -> T
where
    F: Fn(&BudgetChild) -> Result<T, String> + Send + Sync + 'static,
    T: Send + 'static,
{
    match run_under_budget(budget, attempt) {
        SpawnOutcome::Passed(value) => value,
        SpawnOutcome::Reported(failure) => panic!("{what}: {failure}"),
        SpawnOutcome::Disconnected(attempt_no) => {
            panic!("{what}: the attempt ended without a verdict (attempt {attempt_no})")
        },
        SpawnOutcome::Overran(overruns, killed_pid) => panic!(
            "{what}: exceeded its {budget:?} budget on 2 consecutive attempts \
             (latencies {overruns:?}).{} A regression would overrun every \
             attempt, so this failure is real — see #1697 for the \
             windows-latest flake this budget exists to bound.",
            match killed_pid {
                Some(pid) => format!(" The overrunning child (pid {pid}) was killed and reaped."),
                None => String::new(),
            }
        ),
    }
}

/// [`assert_spawn_within`] for async tests: the budgeted attempt runs on the
/// blocking pool, and the budget's own panic diagnosis is resumed verbatim.
///
/// The blocking-pool placement is load-bearing, not cosmetic: an async
/// behavioral test's wiremock server polls on the test's current-thread
/// runtime, so waiting for the child on the runtime thread would starve the
/// mock server and hang the child until the budget killed it. And because
/// `assert_spawn_within` reports overruns by panicking, a flat
/// `JoinHandle::await` would flatten that diagnosis into a bare `JoinError`;
/// this resumes the original panic payload instead, and names a verdict-less
/// worker as its own failure.
///
/// # Panics
///
/// Panics with the attempt's own verdict when it reports a failure, and with
/// `assert_spawn_within`'s measured-latency diagnosis when both attempts
/// overrun their budget.
pub(crate) async fn assert_spawn_within_blocking<F>(
    budget: Duration,
    what: &'static str,
    attempt: F,
) where
    F: Fn(&BudgetChild) -> Result<(), String> + Send + Sync + 'static,
{
    tokio::task::spawn_blocking(move || assert_spawn_within(budget, what, attempt))
        .await
        .unwrap_or_else(|join_error| match join_error.try_into_panic() {
            Ok(payload) => std::panic::resume_unwind(payload),
            Err(join_error) => {
                panic!("budget worker did not report a verdict: {join_error}")
            },
        });
}

/// [`assert_spawn_within_output`] for async tests: the budgeted attempt runs
/// on the blocking pool, and the attempt's own value is handed back.
///
/// Same two properties as its synchronous twin, and the blocking-pool
/// placement is load-bearing for the same reason it is in
/// [`assert_spawn_within_blocking`]: the attempt's wait must not sit on the
/// test's runtime thread, where it would starve the mock server the spawned
/// binary is about to call.
///
/// The closure is `'static`, so it carries the values it needs BY VALUE: it
/// cannot borrow the test's harness. [`std_scraper_cmd`] is the seam for
/// that — it takes the URL and the output path as arguments instead of
/// reading them off a borrowed harness.
pub(crate) async fn assert_spawn_within_output_blocking<T, F>(
    budget: Duration,
    what: &'static str,
    attempt: F,
) -> T
where
    F: Fn(&BudgetChild) -> Result<T, String> + Send + Sync + 'static,
    T: Send + 'static,
{
    tokio::task::spawn_blocking(move || assert_spawn_within_output(budget, what, attempt))
        .await
        .unwrap_or_else(|join_error| match join_error.try_into_panic() {
            Ok(payload) => std::panic::resume_unwind(payload),
            Err(join_error) => {
                panic!("budget worker did not report a verdict: {join_error}")
            },
        })
}

/// Spawn a pre-built command under the shared [`SPAWN_LATENCY_BUDGET`] and
/// hand its captured [`std::process::Output`] back to the caller, feeding
/// `stdin` to the child when present.
///
/// This is the common shape of the budgeted spawn sites (#2658 backlog):
/// build the [`std_cmd`] arguments at the call site, call this, then assert
/// on the returned output OUTSIDE the budget — an assert inside the closure
/// would judge the output of a child the budget may have killed. The attempt
/// closure is `Fn` (it runs once per attempt) and `std::process::Command` has
/// no `Clone`, so the builder is snapshotted into owned parts here and a
/// fresh command is rebuilt per attempt; `get_envs` already collapses each
/// variable to its final state, so the rebuild is exact.
pub(crate) async fn spawn_budgeted(
    what: &'static str,
    cmd: std::process::Command,
    stdin: Option<&[u8]>,
) -> std::process::Output {
    spawn_budgeted_with(SPAWN_LATENCY_BUDGET, what, cmd, stdin).await
}

/// [`spawn_budgeted`] with an explicit per-site budget, for the sites whose
/// REAL latency legitimately exceeds [`SPAWN_LATENCY_BUDGET`] on a loaded
/// runner.
///
/// The SSRF e2e rows are the case: on `windows-latest` the trybuild
/// `compile_fail_cases_fail_to_compile` build compiles the whole crate plus
/// BoringSSL for ~10 minutes, and a row spawning the binary inside that
/// window measured 83-86 s against 0.6-0.8 s on an idle Linux box (issue
/// #2658). That is load, not a hang, so the shared 60 s budget — sized for
/// sites whose healthy latency is milliseconds — reported a false failure
/// there: the first attempt was killed at its budget and the retry passed,
/// which is exactly the `fail-if-flaky` shape the lane must never produce.
///
/// A budget this file still owns the semantics of: an attempt that overruns
/// it is killed, reaped and retried ONCE, and a second overrun fails the
/// test naming the latencies it MEASURED. Enlarging the number for a site
/// whose ceiling is real widens hang tolerance for that site alone; it does
/// not stop bounding hangs, because a genuine hang has no ceiling of its own.
pub(crate) async fn spawn_budgeted_with(
    budget: Duration,
    what: &'static str,
    cmd: std::process::Command,
    stdin: Option<&[u8]>,
) -> std::process::Output {
    use std::ffi::{OsStr, OsString};
    let stdin = stdin.map(<[u8]>::to_vec);
    let program = cmd.get_program().to_os_string();
    let args: Vec<OsString> = cmd.get_args().map(OsStr::to_os_string).collect();
    let envs: Vec<(OsString, Option<OsString>)> = cmd
        .get_envs()
        .map(|(key, value)| (key.to_os_string(), value.map(OsStr::to_os_string)))
        .collect();
    assert_spawn_within_output_blocking(budget, what, move |child| {
        let mut command = std::process::Command::new(&program);
        command.args(&args);
        for (key, value) in &envs {
            match value {
                Some(value) => {
                    command.env(key, value);
                },
                None => {
                    command.env_remove(key);
                },
            }
        }
        match stdin.as_deref() {
            Some(input) => child.output_with_stdin(command, input),
            None => child.output(command),
        }
    })
    .await
}

/// Sealed verdict of [`run_under_budget`], which [`assert_spawn_within`] turns
/// into a panic.
///
/// The budget loop is its own function so the budget property can be asserted
/// on the waits the harness MEASURED, instead of on a caller's wall clock: the
/// clock also pays for two thread spawns, the panic hook, backtrace
/// symbolization and unwinding. On `windows-latest` that overhead measured
/// 398 ms against 211 ms of real waits, so a bound derived from the waits alone
/// failed while every wait was inside its budget (#2063).
#[derive(Debug)]
enum SpawnOutcome<T> {
    /// The attempt reported success inside its budget, carrying its value.
    Passed(T),
    /// The attempt produced its own failure verdict.
    Reported(String),
    /// The attempt ended without a verdict (its sender was dropped).
    Disconnected(u8),
    /// Both attempts overran, carrying each attempt's measured wait and, when
    /// the attempt held a spawned child, its OS id — killed and reaped by the
    /// harness (#2387).
    Overran(Vec<Duration>, Option<u32>),
}

/// Run `attempt` up to twice under a wall-clock budget, killing each
/// overrunning attempt's child and recording how long the attempt ran.
///
/// The attempt's value travels back through the same channel as its verdict,
/// so the caller can assert on it OUTSIDE the budgeted closure (see
/// [`assert_spawn_within_output`]).
fn run_under_budget<T, F>(budget: Duration, attempt: F) -> SpawnOutcome<T>
where
    F: Fn(&BudgetChild) -> Result<T, String> + Send + Sync + 'static,
    T: Send + 'static,
{
    let attempt = std::sync::Arc::new(attempt);
    // #1697: the budget covers the SPAWN, never a compiler invocation.
    // `webfang_path()` falls back to `cargo build` when `CARGO_BIN_EXE_webfang`
    // is unset — which it always is here, since the binary is owned by the
    // sibling crate `webfang_cli`. Resolving it before the clock starts keeps a
    // cold target directory from being charged to the spawn latency.
    let _ = webfang_path();
    let mut overruns: Vec<Duration> = Vec::new();
    let mut killed_pid: Option<u32> = None;
    for attempt_no in 1..=2u8 {
        let started = Instant::now();
        let (tx, rx) = std::sync::mpsc::channel::<Result<T, String>>();
        let worker = std::sync::Arc::clone(&attempt);
        let worker_child = BudgetChild::new();
        let child = worker_child.clone();
        let handle = std::thread::spawn(move || {
            let _ = tx.send(worker(&worker_child));
        });
        match rx.recv_timeout(budget) {
            Ok(Ok(value)) => return SpawnOutcome::Passed(value),
            Ok(Err(failure)) => return SpawnOutcome::Reported(failure),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                overruns.push(started.elapsed());
                // #2387: kill the overrunning child so the worker's wait
                // returns and the thread finishes — the abandoned thread of
                // #1697 is exactly what nextest reported as LEAK. The join is
                // bounded by the kill UNBLOCKING the poll; it assumes the
                // killed child is the last holder of its piped stdout/stderr
                // (a grandchild inheriting the pipes would hold the reader
                // threads open — neither current budget caller spawns
                // subprocesses; #2387 review, resilience R4-1). A join error
                // means the worker panicked after the timeout, and its
                // verdict was already lost to the budget — the overrun itself
                // is what the caller asked to know.
                let pid = child.pid();
                if child.kill() {
                    killed_pid = pid;
                    let _ = handle.join();
                }
                // No registered child, or one that already self-exited →
                // nothing to unblock; the attempt is abandoned, the semantics
                // the closure-only unit tests pin.
            },
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                return SpawnOutcome::Disconnected(attempt_no)
            },
        }
    }
    SpawnOutcome::Overran(overruns, killed_pid)
}

/// The child of one budget attempt, registered so the budget owner can kill
/// it when the attempt overruns (#2387).
///
/// [`Self::output`] is the `assert_cmd::Command::output()` twin for the
/// budget machinery: stdout/stderr are piped, the live child stays in a
/// shared slot for the duration of the wait, and the wait itself is a
/// `try_wait` poll whose locks are held for one poll only, never across the
/// sleep. When the budget owner kills the child, the poll observes the exit
/// and the worker finishes instead of being abandoned. stdin is `null`
/// unless the caller feeds it through [`Self::output_with_stdin`].
#[derive(Clone)]
pub(crate) struct BudgetChild {
    slot: std::sync::Arc<std::sync::Mutex<Option<Child>>>,
}

impl BudgetChild {
    fn new() -> Self {
        Self {
            slot: std::sync::Arc::new(std::sync::Mutex::new(None)),
        }
    }

    /// Poisoned harness state is never fatal: the recovered guard still
    /// grants exclusive access (project rule). The only possible poisoner is
    /// a worker thread that panicked mid-poll.
    fn lock_slot(&self) -> std::sync::MutexGuard<'_, Option<Child>> {
        self.slot
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Spawn `cmd` and wait for it to exit, capturing its output. The
    /// child's stdin is `null` — an immediately-readable EOF.
    pub(crate) fn output(
        &self,
        cmd: std::process::Command,
    ) -> Result<std::process::Output, String> {
        self.run(cmd, None)
    }

    /// [`Self::output`] twin for attempts that feed the child's stdin (the
    /// `--batch` URL list): `input` is written to the child's pipe on its own
    /// thread and the pipe is then dropped, so the child sees the bytes
    /// followed by EOF. A child that exits without reading gets EPIPE — the
    /// write error is ignored and the exit status stays the verdict.
    pub(crate) fn output_with_stdin(
        &self,
        cmd: std::process::Command,
        input: &[u8],
    ) -> Result<std::process::Output, String> {
        // The budgeted closure is `Fn` — it runs once per attempt, so it can
        // only BORROW the captured input. The writer thread needs an owned
        // copy, made here on each attempt.
        self.run(cmd, Some(input.to_vec()))
    }

    /// Shared spawn-and-wait behind [`Self::output`] and
    /// [`Self::output_with_stdin`].
    fn run(
        &self,
        mut cmd: std::process::Command,
        stdin_input: Option<Vec<u8>>,
    ) -> Result<std::process::Output, String> {
        use std::io::Read;
        use std::process::Stdio;

        if stdin_input.is_some() {
            cmd.stdin(Stdio::piped());
        } else {
            cmd.stdin(Stdio::null());
        }
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        let child = cmd
            .spawn()
            .map_err(|e| format!("could not spawn the binary: {e}"))?;
        // Register FIRST, then take the pipes through the slot: the budget
        // owner may fire between spawn and registration, and everything after
        // the registration is inside one lock. The residual window — spawn to
        // register — is a few statements against a seconds-long budget.
        *self.lock_slot() = Some(child);
        let (stdout, stderr, stdin_pipe) = {
            let mut guard = self.lock_slot();
            let registered = guard
                .as_mut()
                .expect("child was just registered into the slot");
            (
                registered.stdout.take(),
                registered.stderr.take(),
                registered.stdin.take(),
            )
        };

        // Feed stdin on its own thread: the write can block when the child
        // stops reading and the input exceeds the OS pipe buffer, and this
        // thread must stay free for the poll loop below (#2387).
        let stdin_writer = std::thread::spawn(move || {
            use std::io::Write;
            if let (Some(mut pipe), Some(input)) = (stdin_pipe, stdin_input) {
                let _ = pipe.write_all(&input);
            }
            // Dropping `pipe` here closes the write end: the child sees EOF.
        });

        // The pipes are drained on their own threads so a chatty child can
        // never fill the OS pipe buffer and block a process that would
        // otherwise exit; both readers end when the child does.
        let stdout_reader = std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut pipe) = stdout {
                let _ = pipe.read_to_end(&mut buf);
            }
            buf
        });
        let stderr_reader = std::thread::spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut pipe) = stderr {
                let _ = pipe.read_to_end(&mut buf);
            }
            buf
        });

        let status = loop {
            let next = match self.lock_slot().as_mut() {
                // INVARIANT: the slot is Some for the whole poll — the worker
                // registers before polling and empties it only in the cleanup
                // below. The arm is a fail-loud guard, not a reachable state.
                Some(child) => match child.try_wait() {
                    Ok(next) => next,
                    // A poll error must not leave the child registered with
                    // its pipe readers blocked — that is the leaked-process
                    // class this machinery exists to remove (#2387 review,
                    // resilience R4-2). Kill, unregister, report.
                    Err(e) => {
                        let _ = child.kill();
                        self.lock_slot().take();
                        return Err(format!("could not poll the binary: {e}"));
                    },
                },
                None => return Err("the binary vanished from the budget slot".to_owned()),
            };
            if let Some(status) = next {
                break status;
            }
            std::thread::sleep(BUDGET_POLL_INTERVAL);
        };
        let stdout = stdout_reader
            .join()
            .expect("stdout pipe reader thread cannot panic");
        let stderr = stderr_reader
            .join()
            .expect("stderr pipe reader thread cannot panic");
        let _ = stdin_writer.join();
        self.lock_slot().take();
        Ok(std::process::Output {
            status,
            stdout,
            stderr,
        })
    }

    /// Kill the child if one is registered, reporting whether the kill was
    /// actually DELIVERED — `Child::kill` errs on an already-exited child, so
    /// `false` also covers a child that self-exited at the budget boundary
    /// (the Overran panic then stays silent about the pid instead of claiming
    /// a kill that never happened; #2387 review). `false` also covers the
    /// "attempt spawned nothing" case, which keeps the abandon semantics.
    fn kill(&self) -> bool {
        match self.lock_slot().as_mut() {
            Some(child) => child.kill().is_ok(),
            None => false,
        }
    }

    /// OS id of the registered child, for the overran panic message.
    fn pid(&self) -> Option<u32> {
        self.lock_slot().as_ref().map(Child::id)
    }
}

/// Granularity of the `try_wait` poll in [`BudgetChild::output`]. The budget
/// is seconds; a 10 ms poll costs at most one interval of detection lag and
/// holds the mutex for microseconds.
const BUDGET_POLL_INTERVAL: Duration = Duration::from_millis(10);

/// The env names a spawned binary must never inherit: `WEBFANG_*` (every flag
/// override and the crash-point arming var) plus `AI_MODEL_ID`.
///
/// Split from [`strip_poisoned_env`] because the signal harness spawns through
/// `std::process::Command` rather than `assert_cmd::Command`, and the two
/// types share no deref: the LIST is the policy and lives here once, while each
/// caller removes it from the command type it holds.
pub(crate) fn poisoned_env_names() -> Vec<String> {
    std::env::vars()
        .filter(|(k, _)| k.starts_with("WEBFANG_") || k == "AI_MODEL_ID")
        .map(|(k, _)| k)
        .collect()
}

/// Strip `WEBFANG_*` / `AI_MODEL_ID` from a spawned binary command so runs
/// stay hermetic even when CI bug-discovery workflows poison the environment.
pub(crate) fn strip_poisoned_env(cmd: &mut Command) {
    for key in poisoned_env_names() {
        cmd.env_remove(&key);
    }
}

/// Remove all `WEBFANG_*` and `AI_MODEL_ID` env vars from a command so tests
/// are hermetic even when CI bug-discovery workflows poison the environment,
/// and point `XDG_CACHE_HOME` at a fresh per-invocation temp directory.
///
/// The AI model env names (`WEBFANG_AI_MODEL_ID`, `AI_MODEL_ID`) are kept in
/// the strip list even though nothing reads them any more — the migration
/// shims that used to are retired (issue #2119) — because a name that is
/// stripped today must not start being honoured by a future flag, and
/// removing it from the list would make that a silent difference.
///
/// Hermetic cache: checkpointing is opt-in (F-01: default flags resolve to
/// `Disabled`), but an explicit `--resume`/`--state-dir` run still loads
/// and saves checkpoint state under the cache. Parallel behavioral tests
/// all run against `127.0.0.1` wiremock servers
/// with ephemeral ports, and the OS reuses recently freed ports within one
/// test-binary run, so a visited URL recorded by one test
/// (`http://127.0.0.1:<port>/page1`) can collide with a later test whose
/// server drew the same port: the engine then treats that test's seed or
/// pages as already visited and crawls nothing ("expected /page1 to be
/// crawled, got 0"). The resume state file is worse — it is keyed by host
/// WITHOUT the port (`127.0.0.1.json`), so it collides across every
/// wiremock test. Giving each spawned binary its own cache base keeps both
/// state files per-test without changing any production default.
fn sanitize_std_env() -> std::process::Command {
    let mut cmd = std::process::Command::new(webfang_path());
    for key in poisoned_env_names() {
        cmd.env_remove(&key);
    }
    // SSRF entry-guard allowance (F-06 + F-32, #1217): every behavioral
    // mock binds 127.0.0.1 — a forbidden literal the production request
    // path now rejects — so the harness disarms ONLY the entry layer for
    // spawned binaries. Production never sets this; the entry-guard
    // regression test opts back out with `.env_remove(...)`.
    cmd.env(
        webfang_core::domain::ssrf_guard::DISABLE_ENTRY_GUARD_ENV,
        "1",
    );
    cmd.env("XDG_CACHE_HOME", hermetic_cache_dir());
    // Config gets the same treatment, and for a stronger reason than the
    // cache: the CLI resolves its config file through `WEBFANG_CONFIG`
    // (`cli::config::load_config_defaults`), so pointing that at a file that
    // carries no settings means a spawned binary can never read the
    // developer's real `~/.config/webfang/config.toml`, and the run cannot
    // depend on the operator's machine. A per-test `.env("WEBFANG_CONFIG", …)`
    // applied after `cmd()` still wins: both writes land in the same env map,
    // and the last write for a key is the one applied at spawn.
    cmd.env("WEBFANG_CONFIG", hermetic_empty_config_file());
    cmd
}

/// The std twin of [`cmd`]: the same sanitized environment and the same
/// binary, built for attempts that run under [`assert_spawn_within`] — there
/// the child must be spawned through [`BudgetChild::output`] so the harness
/// can kill an overrunning spawn (#2387), and `assert_cmd::Command` exposes
/// no handle to it.
pub(crate) fn std_cmd() -> std::process::Command {
    sanitize_std_env()
}

/// The std twin of [`BehavioralTest::scraper_cmd`]: the same binary, the same
/// hermetic environment and the same `--url`/`--output` pair, built for
/// attempts that run under the spawn budget.
///
/// The URL and the output path are ARGUMENTS instead of harness fields
/// because the budgeted closure must be `'static` — it moves onto the
/// blocking pool, so it cannot borrow the [`BehavioralTest`]. One seam for
/// both shapes keeps the two from drifting: [`BehavioralTest::scraper_cmd`]
/// builds its own command through this very function.
pub(crate) fn std_scraper_cmd(url: &str, out: &Path) -> std::process::Command {
    let mut cmd = std_cmd();
    cmd.arg("--url").arg(url).arg("--output").arg(out);
    cmd
}

/// Unique cache base directory for one spawned-binary invocation.
///
/// Created eagerly so no code path observes a missing parent. The `Command`
/// cannot own the directory's lifetime, so it is intentionally left for the
/// OS temp cleanup to reclaim.
pub(crate) fn hermetic_cache_dir() -> std::path::PathBuf {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("webfang-test-cache-{}-{n}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// An EMPTY config file for one spawned-binary invocation — the hermetic twin
/// of [`hermetic_cache_dir`].
///
/// This used to hand back a path that was never created, which was safe only
/// while an explicit `WEBFANG_CONFIG` degraded silently. Since #1659 an
/// override is a statement of intent: `load_config_defaults` rejects a
/// relative, missing, or unreadable one instead of falling back to defaults,
/// so pointing every spawned binary at an absent path would fail every test
/// in the suite at step 5 of startup.
///
/// An empty file is the equivalent that survives the strict contract.
/// `ConfigDefaults` is `#[serde(default)]`, so empty TOML parses to exactly
/// the same all-`None` defaults the absent file used to produce — hermetic,
/// without depending on a fallback the loader no longer offers. The
/// alternative, pointing at a *valid* config, would leak real settings into
/// every test; that is why the file is empty rather than representative.
/// `strip_poisoned_env` removes the developer's own `WEBFANG_CONFIG` on the
/// way in, so nothing from outside the process can land here either.
pub(crate) fn hermetic_empty_config_file() -> std::path::PathBuf {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "webfang-test-empty-config-{}-{n}.toml",
        std::process::id()
    ));
    std::fs::write(&path, "").expect("create empty hermetic config.toml");
    path
}

// ---------------------------------------------------------------------------
// Child-process signal harness (#1292, #2244)
// ---------------------------------------------------------------------------
//
// Every test that INTERRUPTS a real child needs the same five pieces: a spawn
// carrying the harness's hermetic env, a handle that cannot leak the child, a
// deterministic wait for the k-th page fetch, a POSIX signal without `unsafe`,
// and a bounded wait for the exit. They used to live twice — in
// `behavioral/cli/signal_lifecycle_test.rs` and `tests/crash_matrix_test.rs` —
// until the duplication ratchet caught the copy (PR #2268).

/// How long a child may take to exit after the signal before the test fails.
pub(crate) const EXIT_TIMEOUT: Duration = Duration::from_secs(60);

/// Upper bound on the Drop-time reap. `Child::kill` is SIGKILL on Unix and
/// TerminateProcess on Windows — both immediate — so a child still unreaped
/// after this window is not going to be. The bound is the point: a stuck
/// child must not block the panic unwind that is running the cleanup and
/// hide the assertion that caused it. Leaking a zombie beats hanging a test.
pub(crate) const REAP_TIMEOUT: Duration = Duration::from_secs(5);

/// Poll interval while waiting for request counts and child exit.
pub(crate) const POLL: Duration = Duration::from_millis(50);

/// Per-page response delay: slows the crawl enough that a signal always
/// lands mid-run, without making the test slow.
pub(crate) const PAGE_DELAY: Duration = Duration::from_millis(200);

/// Upper bound on the wait for the k-th page fetch: a crawl that never
/// reaches it is stalled, and saying so is more useful than hanging.
const FETCH_TIMEOUT: Duration = Duration::from_secs(30);

/// Count GETs to real content pages (anything that is not `/robots.txt` and
/// not the sitemap) — the deterministic "page fetch" metric behind every
/// signal assertion: the trigger is a request wiremock OBSERVED, never a
/// sleep.
pub(crate) async fn count_page_fetches(server: &MockServer) -> usize {
    server
        .received_requests()
        .await
        .expect("request log")
        .iter()
        .filter(|r| {
            let p = r.url.path();
            p != "/robots.txt" && !p.ends_with("sitemap.xml")
        })
        .count()
}

/// Poll until the server has seen at least `k` page fetches (the
/// deterministic signal trigger), bounded by [`FETCH_TIMEOUT`].
/// Wait until the server has OBSERVED a `GET` to a real content page — the
/// sitemap, `robots.txt` and every `POST` (notably the embeddings probe the
/// clean-ai mount answers) do not qualify.
///
/// [`count_page_fetches`] cannot be used as a signal trigger for a run whose
/// threads also hit the same server: its filter excludes only `robots.txt`
/// and the sitemap, so a request body any method can satisfy it. Behind a
/// clean-ai run the embeddings probe reaches `/v1/embeddings` during
/// startup, before the orchestrator installs the signal handler, which let a
/// SIGINT land in the default disposition and killed the child instead of
/// draining its in-flight work (push run `47772805172`, attempt 1,
/// `child must die by SIGKILL(9); exit code
/// ExitStatus(unix_wait_status(2))`).
pub(crate) async fn wait_content_get(server: &MockServer) {
    let deadline = Instant::now() + FETCH_TIMEOUT;
    loop {
        let observed = server
            .received_requests()
            .await
            .expect("request log")
            .iter()
            .any(|r| {
                r.method == Method::GET
                    && r.url.path() != "/robots.txt"
                    && !r.url.path().ends_with("sitemap.xml")
            });
        if observed {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the crawl never issued a content GET, so the drain cannot be observed"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Poll until the server has seen at least `k` page fetches (the
/// deterministic signal trigger), bounded by [`FETCH_TIMEOUT`].
pub(crate) async fn wait_for_page_fetches(server: &MockServer, k: usize) {
    let deadline = Instant::now() + FETCH_TIMEOUT;
    loop {
        if count_page_fetches(server).await >= k {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "server never reached {k} page fetches — crawl stalled"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Send `signal` to `child` via the system `kill` binary: the crate forbids
/// `unsafe`, so there is no `libc::kill`, and the OS-level trigger goes
/// through `kill(1)` instead.
pub(crate) fn send_signal(child: &Child, signal: &str, what: &str) {
    let status = std::process::Command::new("kill")
        .arg(format!("-{signal}"))
        .arg(child.id().to_string())
        .status()
        .unwrap_or_else(|e| panic!("{what}: invoking kill failed: {e}"));
    assert!(
        status.success(),
        "{what}: kill -{signal} {} must succeed",
        child.id()
    );
}

/// A `Child` that dies with its handle. `std::process::Child` has no
/// kill-on-drop (that is `tokio::process::Command`'s), and a dropped `Child`
/// does not reap: a crawl still running when an assertion panics survives the
/// test and nextest reports it LEAKY, burying the real failure under process
/// noise — the exact `FL+LK` shape recorded in #1631. `Deref` keeps
/// `send_signal`/`wait_exit` reading the handle they always did.
///
/// The `Drop` reaps as well as kills, because a kill request alone leaves a
/// zombie occupying the process table, and nextest's leak check looks there.
pub(crate) struct KillOnDrop(pub Child);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        // Disarm BEFORE signalling. A reaped child's PID is free for reuse,
        // and `Child::kill` targets the stored numeric PID, so an
        // unconditional kill here could SIGKILL an unrelated process that
        // inherited it — on a shared CI runner that is someone else's job.
        // `try_wait` reports `Some` once the child is reaped (std caches the
        // status), which is the only safe way to learn that.
        if self.0.try_wait().is_ok_and(|status| status.is_some()) {
            return;
        }

        // Known unreaped: request termination, then reap. BOUNDED, because
        // this runs while a panic unwinds and a child that ignores the kill
        // must not block the unwind and hide the assertion that caused it.
        // Both results are deliberately ignored: on the happy path the kill
        // is a no-op, and on the failure path the cleanup is best effort.
        let _ = self.0.kill();
        let deadline = Instant::now() + REAP_TIMEOUT;
        while Instant::now() < deadline {
            match self.0.try_wait() {
                // Reaped, or unanswerable — either way, stop waiting.
                Ok(Some(_)) | Err(_) => return,
                Ok(None) => std::thread::sleep(POLL),
            }
        }
    }
}

impl std::ops::Deref for KillOnDrop {
    type Target = Child;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for KillOnDrop {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

/// Spawn the real binary with piped output and the harness's hermetic env, as
/// a bare `std::process::Command` — needed because the test must hold the
/// child handle to deliver the signal.
pub(crate) fn spawn_webfang(args: &[String], cache_dir: &Path, what: &str) -> KillOnDrop {
    spawn_webfang_with(args, cache_dir, what, |_| {})
}

/// [`spawn_webfang`] plus a hook to adjust the command before spawn — for the
/// rows that need their own stdio or an extra env var (the crash matrix arms
/// `WEBFANG_CRASH_AT` this way, AFTER the strip, so the parent process can
/// never poison the armed point).
///
/// Hermeticity matches [`std_cmd`]: the poisoned names are stripped, the
/// cache is per-invocation, and `WEBFANG_CONFIG` points at an empty file. The
/// config matters for the same reason it does there — without a replacement
/// the child falls back to the developer's `~/.config/webfang/config.toml`,
/// and a real file enabling `clean-ai` would route the export through the AI
/// drain, a path these tests must not depend on.
/// Args for a single-page scrape of the mounted fixture: the url, one page, no
/// robots, and the test's own output directory. Callers append what their case
/// needs (`--quiet`, `--max-retries`, ...) instead of repeating the prefix: the
/// prefix is shared by the signal and crash-injection suites, and an inline
/// copy is an exact jscpd clone that fails the duplication ratchet.
pub(crate) fn single_page_scrape_args(t: &BehavioralTest) -> Vec<String> {
    vec![
        "--url".to_string(),
        format!("{}/", t.server.uri()),
        "--single-page".to_string(),
        "--ignore-robots".to_string(),
        "--output".to_string(),
        t.out.path().display().to_string(),
    ]
}

pub(crate) fn spawn_webfang_with(
    args: &[String],
    cache_dir: &Path,
    what: &str,
    configure: impl FnOnce(&mut std::process::Command),
) -> KillOnDrop {
    let mut c = std::process::Command::new(webfang_path());
    c.args(args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    for key in poisoned_env_names() {
        c.env_remove(&key);
    }
    c.env("XDG_CACHE_HOME", cache_dir);
    c.env("WEBFANG_CONFIG", hermetic_empty_config_file());
    // SSRF entry-guard allowance (F-06 + F-32, #1217): the mock binds
    // 127.0.0.1, a forbidden literal — disarm ONLY the entry layer.
    c.env(
        webfang_core::domain::ssrf_guard::DISABLE_ENTRY_GUARD_ENV,
        "1",
    );
    configure(&mut c);
    KillOnDrop(
        c.spawn()
            .unwrap_or_else(|e| panic!("{what}: spawn failed: {e}")),
    )
}

/// Wait for the signalled child to exit; fail (after SIGKILL) if it exceeds
/// [`EXIT_TIMEOUT`] — a shutdown must not hang. Returns the exit status plus
/// the captured stderr, so a death by an unexpected signal can name its cause
/// instead of leaving a bare wait status.
///
/// Takes the [`KillOnDrop`] handle by value: `Deref` covers the method calls
/// below, but a by-value argument needs the guard itself so the kill-on-drop
/// guarantee survives this call too.
pub(crate) fn wait_exit(mut child: KillOnDrop, what: &str) -> (ExitStatus, String) {
    use std::io::Read;

    let deadline = Instant::now() + EXIT_TIMEOUT;
    loop {
        match child.try_wait().expect("try_wait") {
            Some(status) => {
                // The child is reaped and its stderr write-end is closed, so
                // draining the pipe to EOF cannot block.
                let mut stderr = String::new();
                child
                    .stderr
                    .take()
                    .expect("stderr pipe")
                    .read_to_string(&mut stderr)
                    .unwrap_or_default();
                return (status, stderr);
            },
            None => {
                assert!(
                    Instant::now() < deadline,
                    "{what}: child did not exit within {EXIT_TIMEOUT:?} — shutdown hung"
                );
                std::thread::sleep(POLL);
            },
        }
    }
}

/// Mount a single catch-all page on the test's mock server.
///
/// One mount serves both directions, which is why it is a shared helper: a run
/// that PASSES validation gets a hermetic, instant success target instead of
/// the real network, AND a run that should have been rejected still resolves
/// its mock if the rejection regresses — observed as exit 0 rather than as a
/// network error, which is the failure mode that hides.
pub(crate) async fn mount_single_page_site(t: &BehavioralTest) {
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_string(
            "<html><body><article><h1>Page</h1>\
             <p>Substantive content long enough to clear the fifty character \
             minimum content guard comfortably.</p></article></body></html>",
        ))
        .mount(&t.server)
        .await;
}

/// Shared test harness: one mock server + one temp output directory.
pub(crate) struct BehavioralTest {
    pub server: wiremock::MockServer,
    pub out: tempfile::TempDir,
}

impl BehavioralTest {
    /// Spin up a fresh mock server and temp directory.
    pub async fn new() -> Self {
        Self {
            server: wiremock::MockServer::start().await,
            out: tempfile::TempDir::new().expect("create temp output dir"),
        }
    }

    /// Build a `Command` for the `webfang` binary with `--url` and
    /// `--output` pre-filled to this harness's server and temp dir.
    pub fn scraper_cmd(&self) -> assert_cmd::Command {
        Command::from_std(std_scraper_cmd(&self.server.uri(), self.out.path()))
    }

    /// Recursively find all files matching the given extension inside the
    /// output directory (files live in domain subdirs).
    pub fn find_files(&self, ext: &str) -> Vec<std::path::PathBuf> {
        walkdir::WalkDir::new(self.out.path())
            .into_iter()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_type().is_file())
            .filter(|e| e.path().extension().is_some_and(|x| x == ext))
            .map(|e| e.path().to_path_buf())
            .collect()
    }

    /// Read the first `.md` file found in the output directory.
    /// Panics if no `.md` file exists.
    pub fn read_md_content(&self) -> String {
        let md_files = self.find_files("md");
        assert!(
            !md_files.is_empty(),
            "expected at least one .md file in output"
        );
        std::fs::read_to_string(&md_files[0]).expect("read .md file")
    }

    /// Build a `Command` with `--elastic` flag, `--url`, and a fresh SQLite
    /// temp directory for the elastic output path.
    pub fn elastic_cmd(&self) -> assert_cmd::Command {
        let mut cmd = Command::from_std(std_cmd());
        cmd.arg("--elastic")
            .arg("--url")
            .arg(self.server.uri())
            .arg("--output")
            .arg(self.out.path());
        cmd
    }

    /// Build a `Command` with `--resume` flag, `--url`, and the existing
    /// output directory (resume reads from a prior crawl state).
    pub fn resume_cmd(&self) -> assert_cmd::Command {
        let mut cmd = Command::from_std(std_cmd());
        cmd.arg("--resume")
            .arg("--url")
            .arg(self.server.uri())
            .arg("--output")
            .arg(self.out.path());
        cmd
    }

    /// Build a `Command` with `--resume` and a custom `--state-dir`, plus
    /// `--url` and `--output`. The caller supplies a fresh temp dir for the
    /// state so tests never read or write the shared default cache
    /// (`~/.cache/webfang/state`), which collides across wiremock runs because
    /// the state file is keyed by host without the port (`127.0.0.1.json`).
    pub fn state_dir_cmd(&self, state_dir: &Path) -> assert_cmd::Command {
        let mut cmd = Command::from_std(std_cmd());
        cmd.arg("--resume")
            .arg("--state-dir")
            .arg(state_dir)
            .arg("--url")
            .arg(self.server.uri())
            .arg("--output")
            .arg(self.out.path());
        cmd
    }

    /// Count the JSONL records in the export file at `relative` (relative to
    /// the output dir). FIX-0 (#1235): the audit instrument — record
    /// cardinality against the REAL binary, so a writer that duplicates or
    /// drops records fails the test instead of the user finding it in a
    /// downstream RAG pipeline (AUDIT-01 F-02: batch wrote every record
    /// twice; nothing in the suite counted).
    ///
    /// Every non-empty line is one record: the JSONL writer emits one record
    /// per line and the exporter has no multi-line records.
    pub fn record_count(&self, relative: &str) -> usize {
        let path = self.out.path().join(relative);
        let body = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
        body.lines().filter(|l| !l.trim().is_empty()).count()
    }

    /// Register a request-counting mock: responds to `count` GETs on `route`
    /// with `status`/`body`, and FAILS the test on drop if the binary made a
    /// different number of requests (wiremock verifies expectations on
    /// `MockGuard` drop).
    ///
    /// FIX-0 (#1235): the audit instrument for request-count invariants —
    /// the fixture server counted requests at `GET /state`; in tests the
    /// equivalent is a wiremock expectation held by a guard the caller must
    /// keep alive for the whole command.
    ///
    /// Returns the guard: bind it (`let _guard = ...`), NOT `let _ =` — a
    /// dropped guard verifies immediately, before the command runs.
    pub async fn mount_counting(
        &self,
        route: &str,
        count: u64,
        status: u16,
        body: &str,
    ) -> wiremock::MockGuard {
        Mock::given(method("GET"))
            .and(wm_path(route))
            .respond_with(ResponseTemplate::new(status).set_body_string(body))
            .expect(count)
            .mount_as_scoped(&self.server)
            .await
    }
}

/// Register a wiremock mock that responds to GET on the given relative path
/// with an XML sitemap body and `200 OK`.
///
/// The `url` should be the full mock-server URI (e.g. `server.uri()`), and
/// `xml_body` is the raw XML string to return.
pub(crate) async fn mock_sitemap(server: &wiremock::MockServer, url: &str, xml_body: &str) {
    // Extract the path portion from the URL (everything after the host:port)
    let path_part = url.splitn(4, '/').nth(3).unwrap_or("sitemap.xml");

    Mock::given(method("GET"))
        .and(wm_path(format!("/{path_part}")))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_string(xml_body)
                .insert_header("Content-Type", "application/xml"),
        )
        .mount(server)
        .await;
}

/// Minimal article page body carrying enough substantive text to pass the
/// minimum-content guard comfortably.
pub(crate) fn article_page_body(label: &str) -> String {
    format!(
        "<html><body><article><h1>{label}</h1><p>The body of {label} carries enough \
         substantive text to pass the minimum-content guard comfortably.</p></article></body></html>"
    )
}

/// Mount a sitemap named `<name>.xml` listing exactly `locs` on `server`;
/// returns its absolute URL.
pub(crate) async fn mount_named_sitemap(server: &MockServer, name: &str, locs: &[&str]) -> String {
    let sitemap_url = format!("{}/{name}.xml", server.uri());
    let entries: String = locs
        .iter()
        .map(|loc| format!("    <url><loc>{loc}</loc></url>"))
        .collect();
    let xml = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
{entries}
</urlset>"#
    );
    mock_sitemap(server, &sitemap_url, &xml).await;
    sitemap_url
}

/// Build a resumed sitemap run against a fresh `state_dir`: the shared
/// `--use-sitemap` / `--sitemap-url` / `--no-checkpoint` / `--delay-ms 0` /
/// `--quiet` tail on top of [`BehavioralTest::state_dir_cmd`]. Callers append
/// their case-specific flags (a trace file, a dedup policy, ...).
pub(crate) fn state_dir_sitemap_cmd(
    t: &BehavioralTest,
    state_dir: &Path,
    sitemap: &str,
) -> Command {
    let mut cmd = t.state_dir_cmd(state_dir);
    cmd.arg("--use-sitemap")
        .arg("--sitemap-url")
        .arg(sitemap)
        .arg("--no-checkpoint")
        .arg("--delay-ms")
        .arg("0")
        .arg("--quiet");
    cmd
}

/// Spawn `cmd` and require the binary to succeed, naming `what` and the
/// captured stderr when it does not.
pub(crate) fn assert_command_succeeds(mut cmd: Command, what: &str) {
    let output = cmd.output().expect("spawn the webfang binary");
    assert!(
        output.status.success(),
        "{what} must succeed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Register a wiremock mock that responds to GET on `/robots.txt` with the
/// given body and `200 OK`.
pub(crate) async fn mock_robots(server: &wiremock::MockServer, robots_body: &str) {
    Mock::given(method("GET"))
        .and(wm_path("/robots.txt"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_string(robots_body)
                .insert_header("Content-Type", "text/plain"),
        )
        .mount(server)
        .await;
}

/// The output-redaction chain lives in `webfang_test_utils` — the crate
/// every `webfang_*` test target already depends on — and is re-exported here
/// so `crate::redact_nondeterministic` keeps resolving for the test crates
/// that reach this file via `#[path]`.
///
/// #1649: this file used to carry its OWN copy of both functions, and the two
/// copies drifted (only the local one had the `#688` `<TRACE_ID>` rule), so the
/// same output was sanitized differently depending on which harness recorded
/// it. `redact_temp_path` is re-exported alongside the chain because the chain
/// is built on it; `redact_nondeterministic` is the one every consumer uses.
pub(crate) use webfang_test_utils::{redact_nondeterministic, redact_temp_path};

/// Snapshot a stderr blob with the harness temp dir and other
/// non-deterministic output redacted.
///
/// BOTH redaction filters live here, and that is the point. This function had
/// a per-test-file copy in at least two behavioral tests whose only difference
/// was the filter set — one carried the `date:` rule, the other the
/// `Parsed using` rule. Same drift #1649 recorded for `redact_nondeterministic`,
/// one level up: the same output sanitized differently depending on which copy
/// recorded it, which makes a snapshot diff mean two different things.
/// Unifying here means a test cannot silently change what gets redacted by
/// moving.
pub(crate) fn assert_snapshot_redacted(name: &str, dir: &Path, value: impl Into<String>) {
    let redacted = redact_nondeterministic(dir, &value.into());
    let mut settings = insta::Settings::clone_current();
    settings.add_filter(r"date: \d{4}-\d{2}-\d{2}", "date: [DATE]");
    settings.add_filter(r"(?m)^Parsed using .+$", "Parsed using [REDACTED]");
    settings.bind(|| {
        assert_snapshot!(name, redacted);
    });
}

pub(crate) fn assert_snapshot_plain(name: &str, value: impl Into<String>) {
    let mut settings = insta::Settings::clone_current();
    settings.add_filter(r"(?m)^Parsed using .+$", "Parsed using [REDACTED]");
    settings.bind(|| {
        assert_snapshot!(name, value.into());
    });
}

#[cfg(test)]
mod spawn_latency_budget {
    use super::{
        assert_spawn_within, assert_spawn_within_blocking, assert_spawn_within_output,
        assert_spawn_within_output_blocking, run_under_budget, SpawnOutcome, SPAWN_LATENCY_BUDGET,
    };
    use std::time::{Duration, Instant};

    /// The async wrapper must resume the budget's own panic payload: an
    /// overrunning attempt surfaces the harness's measured-latency diagnosis
    /// through `assert_spawn_within_blocking`, never a flattened `JoinError`.
    /// Pinned with a tiny budget against a closure that sleeps far past it.
    #[tokio::test]
    #[should_panic(expected = "exceeded its 100ms budget on 2 consecutive attempts")]
    async fn an_async_overrun_resumes_the_budget_diagnosis() {
        assert_spawn_within_blocking(
            Duration::from_millis(100),
            "async_stuck_spawn",
            move |_child| {
                std::thread::sleep(Duration::from_millis(10 * 100));
                Ok(())
            },
        )
        .await;
    }

    /// The property #1697 needs and that a healthy runner does not show by
    /// itself: an overrunning attempt is ABANDONED at its budget, not allowed
    /// to run to completion. A closure sleeping 20x the budget must therefore
    /// be waited on for ~1x the budget per attempt, not ~20x. Without this the
    /// helper could silently degrade back into "wait for whatever the child
    /// does", which is exactly the 180 s burn it was written to stop.
    ///
    /// This closure spawns nothing, so it pins the wait shape; an attempt
    /// holding a real child is additionally KILLED at the budget — that
    /// contract is pinned by [`issue_2387_an_overrunning_child_is_killed_and_reaped`].
    ///
    /// Asserted on the waits the harness ITSELF measured, never on this test's
    /// wall clock. The clock additionally pays for thread spawn, the panic
    /// hook, backtrace symbolization and unwinding; on `windows-latest` that
    /// overhead measured 398 ms against 211 ms of real waits, which tripped the
    /// old `elapsed < budget * 5` bound while EVERY wait was inside its budget
    /// (#2063). The waits are the property; the machinery is not.
    ///
    /// The 5x upper bound is deliberately loose — the counterexample is 20x —
    /// so a loaded runner's `recv_timeout` overshoot still fits. Worst observed
    /// overshoot is 247 ms against a 100 ms budget on `macos-latest`.
    #[test]
    fn an_overrunning_attempt_is_abandoned_at_its_budget() {
        let budget = Duration::from_millis(100);
        let sleep_ms = 20 * budget.as_millis() as u64;
        let outcome = run_under_budget(budget, move |_child| {
            std::thread::sleep(Duration::from_millis(sleep_ms));
            Ok(())
        });
        let (overruns, killed_pid) = match outcome {
            SpawnOutcome::Overran(overruns, killed_pid) => (overruns, killed_pid),
            other => {
                panic!("a closure outliving its budget must overrun both attempts, got {other:?}")
            },
        };
        assert!(
            killed_pid.is_none(),
            "an attempt that spawned nothing must not report a killed child"
        );
        assert_eq!(
            overruns.len(),
            2,
            "the helper retries once, so both attempts must be abandoned"
        );
        for latency in &overruns {
            assert!(
                *latency >= budget,
                "an abandonment cannot precede its budget, measured {latency:?}"
            );
            assert!(
                *latency < budget * 5,
                "the attempt sleeps {sleep_ms}ms, so an abandonment after \
                 {latency:?} means the budget is not bounding the wait"
            );
        }
    }

    /// The user-visible half of the same contract: an overrunning attempt must
    /// FAIL the caller with its budget and both measured latencies, not return.
    #[test]
    #[should_panic(expected = "stuck_spawn: exceeded its 100ms budget on 2 consecutive attempts")]
    fn issue_2063_an_overrunning_attempt_fails_the_test_naming_its_budget() {
        let budget = Duration::from_millis(100);
        let sleep_ms = 10 * budget.as_millis() as u64;
        assert_spawn_within(budget, "stuck_spawn", move |_child| {
            std::thread::sleep(Duration::from_millis(sleep_ms));
            Ok(())
        });
    }

    /// #2387: when the budget fires on an attempt holding a REAL child, the
    /// harness kills it and the worker finishes — the abandoned thread of
    /// #1697 is exactly what nextest reported as LEAK. The kill is observed
    /// through the child's own death: the worker only reaps the child after
    /// its wait returns, so a pid that disappears proves the thread ended.
    /// Unix-only gate: it needs a spawnable long-running command (`sleep`) and
    /// `/proc/<pid>` liveness. `Child::kill` and the reaping poll are std and
    /// behave identically on Windows, where the LEAK was observed.
    #[cfg(unix)]
    #[test]
    fn issue_2387_an_overrunning_child_is_killed_and_reaped() {
        let budget = Duration::from_millis(500);
        let outcome = run_under_budget(budget, |child| {
            let mut cmd = std::process::Command::new("sleep");
            cmd.arg("30");
            let _ = child.output(cmd);
            Ok(())
        });
        let (overruns, pid) = match outcome {
            SpawnOutcome::Overran(overruns, pid) => (overruns, pid),
            other => panic!("a hanging child must overrun both attempts, got {other:?}"),
        };
        assert_eq!(
            overruns.len(),
            2,
            "the helper retries once, so both attempts must be abandoned"
        );
        let pid = pid.expect("an attempt that spawned a child reports its pid");
        // The child must be gone long before `sleep 30` would end on its own.
        let deadline = Instant::now() + Duration::from_secs(5);
        while std::path::Path::new(&format!("/proc/{pid}")).exists() {
            assert!(
                Instant::now() < deadline,
                "child {pid} is still alive after both attempts overran: \
                 the harness abandoned it instead of killing it"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// The counterpart: a healthy attempt returns immediately and never pays
    /// the budget, so the helper adds no latency to the ~941 tests that spawn
    /// the binary normally.
    ///
    /// The property is the OUTCOME the budget machinery itself measured, not a
    /// caller's wall clock (#2063, #2533 class): `run_under_budget` resolves
    /// `Passed` the instant the worker reports, so a passing attempt never
    /// waits — and a regression that made the helper pay the budget would
    /// surface as `Overran`, not as a stretched clock on a healthy run. The
    /// former `elapsed < 1s` assert measured a sub-millisecond operation on a
    /// shared runner, which is the shape that flakes on a loaded machine while
    /// the product stays healthy.
    ///
    /// These three tests are compiled into every integration-test binary that
    /// includes `cli_harness.rs`, so this one ran in parallel with whatever
    /// else the runner was doing — and whichever of them warmed the binary
    /// first decided whether a cold `cargo build` landed inside this clock.
    /// Warming up front makes the pin independent of test order AND of which
    /// binary happens to run first.
    #[test]
    fn a_healthy_attempt_returns_without_paying_the_budget() {
        let _ = super::webfang_path();
        match run_under_budget(SPAWN_LATENCY_BUDGET, |_child| Ok(())) {
            SpawnOutcome::Passed(_) => {},
            other => {
                panic!("a healthy attempt must return without paying the budget, got {other:?}")
            },
        }
    }

    /// A genuine failure must surface its own message, not be swallowed into
    /// the generic budget panic — otherwise the retry would hide the first
    /// verdict and report a timeout for a test that actually answered wrong.
    #[test]
    #[should_panic(expected = "expected code 64, got 0")]
    fn a_failing_attempt_reports_its_own_verdict() {
        assert_spawn_within(SPAWN_LATENCY_BUDGET, "wrong_code", |_child| {
            Err("expected code 64, got 0".to_owned())
        });
    }

    /// The third way an attempt can end: the worker dies before sending, so its
    /// sender drops and no verdict can ever arrive. The caller must be told
    /// which attempt was lost instead of waiting out a budget for an answer
    /// that is already impossible — an independent verifier found this arm
    /// reachable but unpinned when the retry loop was extracted (#2063).
    #[test]
    #[should_panic(expected = "gone_spawn: the attempt ended without a verdict (attempt 1)")]
    fn issue_2063_a_disconnected_attempt_reports_the_attempt_number() {
        assert_spawn_within(SPAWN_LATENCY_BUDGET, "gone_spawn", |_child| {
            panic!("worker died")
        });
    }

    /// The output variant hands the attempt's own value back to the caller, so
    /// the assertions can live OUTSIDE the budgeted closure.
    ///
    /// This is the property #2658 needs: the caller gets the spawned binary's
    /// exit code and stderr, and asserts on them itself, instead of the
    /// assert living inside a closure whose child the budget may kill.
    #[test]
    fn an_output_attempt_hands_its_value_back() {
        let value =
            assert_spawn_within_output(SPAWN_LATENCY_BUDGET, "value_attempt", |_child| Ok(42usize));
        assert_eq!(
            value, 42,
            "the attempt's own value must reach the caller, or the caller \
             cannot assert on it outside the closure"
        );
    }

    /// The stdin twin feeds the child's pipe and then closes it, so an empty
    /// `--batch` stdin behaves exactly like a null stdin: exit 64 with the
    /// empty-batch message, and the writer thread never hangs the
    /// attempt. The batch behavioral tests pin that REAL bytes arrive (they
    /// pipe URLs and assert success — a null stdin would exit 64 instead).
    #[test]
    fn output_with_stdin_feeds_the_pipe_and_closes_it() {
        let output = assert_spawn_within_output(SPAWN_LATENCY_BUDGET, "stdin_attempt", |child| {
            let mut cmd = super::std_cmd();
            cmd.arg("--batch");
            child.output_with_stdin(cmd, &[])
        });
        assert_eq!(
            output.status.code(),
            Some(64),
            "empty --batch stdin must exit 64; stderr:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("No URLs provided"),
            "stderr must name the empty batch, got: {stderr}"
        );
    }

    /// A budget that fires MUST NOT hand a value back: the child was killed,
    /// so what it "produced" is the output of a dead process.
    ///
    /// Handing it back would let the caller assert on it — and a snapshot
    /// taken from a killed child's output is a `.snap.new` no run ever
    /// produced. The caller must get the budget's own diagnosis instead.
    #[test]
    #[should_panic(expected = "stuck_output_attempt: exceeded its 100ms budget")]
    fn an_overrunning_output_attempt_never_hands_a_value_back() {
        let _ = assert_spawn_within_output(
            Duration::from_millis(100),
            "stuck_output_attempt",
            |_child| {
                std::thread::sleep(Duration::from_millis(10 * 100));
                Ok(0usize)
            },
        );
    }

    /// The async output variant hands the value back too — the blocking-pool
    /// placement must not swallow it.
    #[tokio::test]
    async fn an_async_output_attempt_hands_its_value_back() {
        let value = assert_spawn_within_output_blocking(
            SPAWN_LATENCY_BUDGET,
            "async_value_attempt",
            |_child| Ok(7usize),
        )
        .await;
        assert_eq!(
            value, 7,
            "the async variant must hand the attempt's value back as well"
        );
    }

    /// And it resumes the budget's own diagnosis when the budget fires, the
    /// same way its no-value twin does: a flattened `JoinError` would hide
    /// the latencies that say WHY the attempt overran.
    #[tokio::test]
    #[should_panic(expected = "async_stuck_output_attempt: exceeded its 100ms budget")]
    async fn an_async_overrunning_output_attempt_resumes_the_budget_diagnosis() {
        let _ = assert_spawn_within_output_blocking(
            Duration::from_millis(100),
            "async_stuck_output_attempt",
            |_child| {
                std::thread::sleep(Duration::from_millis(10 * 100));
                Ok(0usize)
            },
        )
        .await;
    }
}

#[cfg(test)]
mod redact_nondeterministic_divergence {
    use super::redact_nondeterministic;
    use std::path::Path;

    /// #1649: the redaction chain used to exist TWICE — here and in
    /// `webfang_test_utils` — and they drifted (only the local copy had the
    /// `#688` `<TRACE_ID>` rule), so the same output was sanitized
    /// differently depending on which harness recorded it. This file now
    /// re-exports the shared implementation, so the equality below is
    /// structural; the test is kept as the pin that says so, and it is the
    /// assertion that fails if anyone reintroduces a local copy.
    ///
    /// It lives here, in the file that used to be the divergent copy, so a
    /// reintroduced copy is caught at the exact place it would be written.
    #[test]
    fn local_harness_and_shared_utils_redact_identically() {
        let dir = Path::new("/tmp/.tmpABC123");
        let input = concat!(
            "wrote /tmp/.tmpABC123/output.md at 2024-03-15T10:30:00.123+01:00 ",
            "on 127.0.0.1:34567 WARN webfang_core::cli::orchestrator ",
            "trace_id=3f2504e0-4f89-11d3-9a0c-0305e82c3301",
        );

        let local = redact_nondeterministic(dir, input);
        let shared = webfang_test_utils::redact_nondeterministic(dir, input);

        assert_eq!(
            local, shared,
            "both paths must apply the same redaction chain (#1649)"
        );
        assert_eq!(
            local,
            "wrote <OUT_DIR>/output.md at <TIMESTAMP> on 127.0.0.1:<PORT> \
             WARN <MODULE> trace_id=<TRACE_ID>"
        );
    }
}
