#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

//! Behavioral tests: the config loader must never lie about what it read (#1659).
//!
//! Before #1659 `ConfigDefaults::load` degraded to defaults on EVERY IO error,
//! so a `config.toml` that was unreadable, was a directory, or was not UTF-8
//! produced a run indistinguishable from one where the operator's config had
//! been applied. Since #1651 `docs/src/cli-reference.md` publishes that
//! fallback as the `WEBFANG_CONFIG` contract, so the dishonesty was public.
//!
//! These tests drive the real binary through the shared harness, because the
//! defect is only observable at the CLI boundary: the exit code and the stderr
//! text an operator actually sees.
//!
//! Run with:
//! `cargo nextest run -p webfang_core --test config_default_contract_test`
//!
//! Scoping notes, stated honestly:
//! - That a VALID override is *applied* (not merely accepted) is pinned by
//!   `budget_override_test`, which already proves TOML values reach the
//!   normalized run. These tests pin the contract around acceptance and
//!   rejection, which is what changed.
//! - `permission_denied` is `#[cfg(unix)]`: the mode bits are the mechanism.
//!   A privileged runner bypasses them, so that test asserts nothing rather
//!   than asserting something the OS will not enforce.

#[path = "common/cli_harness.rs"]
mod common;

use std::path::Path;

use common::{cmd, redact_nondeterministic, BehavioralTest};
use insta::assert_snapshot;
use webfang_core::cli::error::EXIT_CONFIG;
use wiremock::matchers::method;
use wiremock::{Mock, ResponseTemplate};

/// A valid seed URL.
///
/// The failing cases never touch the network — the config gate is step 5 of
/// startup, long before any fetch — but a URL is still required to get past
/// `resolve_url`, which exits 64 without one.
const SEED_URL: &str = "https://example.com/";

/// Assert a snapshot of stderr, redacting the temp dir, ANSI codes, dynamic
/// ports and the trailing OS error detail.
///
/// The `(os error N)` tail is normalized because the same `Io` variant renders
/// `Is a directory (os error 21)` on Linux and a different sentence with a
/// different number elsewhere. The snapshot must pin OUR message — that it
/// names the path and says what went wrong — not the platform's wording.
/// See the filter's own comment for the one place where the *sentence* (not
/// just the number) is OS text and had to collapse too (#1777).
fn assert_stderr_snapshot(name: &str, dir: &Path, stderr: &str) {
    let redacted = redact_nondeterministic(dir, stderr);
    let mut settings = insta::Settings::clone_current();
    // #1777: opening a DIRECTORY as a config file is one operation with two OS
    // sentences — Linux renders `Is a directory (os error 21)`, Windows renders
    // `Access is denied. (os error 5)`. Neither sentence is OUR text, and the
    // two cannot be told apart afterwards on Windows (the permission-denied
    // case renders the same one there), so the snapshot collapses both rather
    // than pinning either platform's wording — the same tradeoff INT-1 (#1631)
    // made for the network-failure surface.
    //
    // This rule must be added BEFORE the `(os error \d+)` rule: it needs the
    // digits still in place to match the whole tail.
    //
    // `Permission denied` is deliberately NOT part of this class. Its own test
    // is `#[cfg(unix)]` — the chmod-000 setup does not exist on Windows — so
    // that snapshot must keep pinning the Unix sentence.
    settings.add_filter(
        r"(?i)(?:is a directory|access is denied\.)\s*\(os error \d+\)",
        "<RUTA_NO_LEGIBLE>",
    );
    settings.add_filter(r"\(os error \d+\)", "(os error N)");
    settings.bind(|| {
        assert_snapshot!(name, redacted);
    });
}

/// Assert a snapshot of stderr that embeds no temp path, and so needs no
/// directory redaction.
///
/// Deliberately defined HERE rather than reusing the harness's
/// `assert_snapshot_plain`: insta derives a snapshot's on-disk folder from the
/// module where `assert_snapshot!` expands, so calling a wrapper that lives in
/// `common` writes the snapshot to `tests/common/snapshots/` — the exact
/// misplacement the shared harness documents. This file is a test-target root,
/// so the snapshot lands in `tests/snapshots/` beside every other one.
///
/// Passing a dummy dir to the redactor is NOT an option: `redact_temp_path`
/// substitutes the directory string wherever it appears, so `Path::new(".")`
/// would rewrite the `.` inside `config.toml` into `<OUT_DIR>` and bake that
/// artifact into the committed snapshot.
fn assert_plain_stderr_snapshot(name: &str, stderr: &str) {
    let mut settings = insta::Settings::clone_current();
    settings.add_filter(r"\x1b\[[0-9;]*m", "");
    settings.bind(|| {
        assert_snapshot!(name, stderr);
    });
}

/// Mount the single discovery request a `--dry-run` makes, so the success
/// cases terminate hermetically without a real fetch.
async fn mount_discovery(t: &BehavioralTest) {
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_string("<html><body>t</body></html>"))
        .mount(&t.server)
        .await;
}

/// Run the binary against `config_path` as an explicit override and assert the
/// run stopped at the config gate with `EXIT_CONFIG`.
///
/// Returns the captured stderr so the caller can pin the message.
fn run_expecting_config_error(config_path: &Path) -> String {
    let out = cmd()
        .arg("--url")
        .arg(SEED_URL)
        .env("WEBFANG_CONFIG", config_path)
        .output()
        .expect("spawn webfang");

    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert_eq!(
        out.status.code(),
        Some(i32::from(EXIT_CONFIG)),
        "an unusable explicit override must exit {EXIT_CONFIG} and name the path.\nstderr:\n{stderr}"
    );
    stderr
}

// ---------------------------------------------------------------------------
// The benign case: a missing PLATFORM DEFAULT still degrades silently
// ---------------------------------------------------------------------------

/// Spawn the binary WITHOUT the harness's `WEBFANG_CONFIG` override and with
/// `XDG_CONFIG_HOME` at `base`, so the PLATFORM path is what gets read;
/// return the full output for the caller to assert.
///
/// One spawn shape for both platform-default tests: they must disagree ONLY
/// in the file they mount, and the jscpd ratchet counts the repetition if
/// they do not share it (the same discipline `run_expecting_config_error`
/// applies to the explicit-override tests).
async fn run_on_platform_default(t: &BehavioralTest, base: &Path) -> std::process::Output {
    t.scraper_cmd()
        .arg("--dry-run")
        // Drop the harness override so the PLATFORM path is what gets read.
        .env_remove("WEBFANG_CONFIG")
        .env("XDG_CONFIG_HOME", base)
        .output()
        .expect("spawn webfang")
}

/// The one degradation that must stay silent: no override, no config file at
/// the platform path. This is the "fresh install" state, and it must NOT start
/// failing — only an explicit override may.
#[tokio::test]
async fn missing_platform_default_config_degrades_silently() {
    let t = BehavioralTest::new().await;
    mount_discovery(&t).await;

    // A config base with nothing in it: <base>/webfang/config.toml is absent.
    let empty_base = tempfile::TempDir::new().expect("create empty config base");

    let out = run_on_platform_default(&t, empty_base.path()).await;
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert_eq!(
        out.status.code(),
        Some(0),
        "a missing platform default must not fail the run.\nstderr:\n{stderr}"
    );
    assert!(
        !stderr.contains("configuration file"),
        "the benign missing-file case must stay silent, got:\n{stderr}"
    );
}

/// The inverted contract #3129: a MALFORMED PLATFORM DEFAULT (no override)
/// stops the run — exit 78, the same verdict an explicit override already gets.
/// #1659 hardened the named file; #3129 closes the remaining gap: a file the
/// DISCOVERY found and the run silently swapped for defaults is the same
/// dishonesty, whichever way the file was found. Only the MISSING file stays
/// silent (the fresh-install state above).
#[tokio::test]
async fn malformed_platform_default_config_exits_78() {
    let t = BehavioralTest::new().await;
    mount_discovery(&t).await;

    let tmp = tempfile::TempDir::new().expect("create temp config base");
    let config_path = tmp.path().join("webfang").join("config.toml");
    std::fs::create_dir_all(config_path.parent().expect("parent exists"))
        .expect("create config dir");
    std::fs::write(&config_path, "this is [[[ not valid toml").expect("write malformed TOML");

    let out = run_on_platform_default(&t, tmp.path()).await;
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert_eq!(
        out.status.code(),
        Some(i32::from(EXIT_CONFIG)),
        "a malformed platform default must stop the run with {EXIT_CONFIG}, not degrade.\nstderr:\n{stderr}"
    );
    assert!(
        stderr.contains("configuration file"),
        "the error must name the offending file, got:\n{stderr}"
    );
    assert_stderr_snapshot("default_config_is_malformed_exits_78", tmp.path(), &stderr);
}

// ---------------------------------------------------------------------------
// The regression: every OTHER IO error used to degrade silently too
// ---------------------------------------------------------------------------

/// The exact reproduction from the issue: the path exists, it is a directory,
/// `read_to_string` fails with `EISDIR`, and before #1659 the run exited 0
/// having silently used defaults.
#[test]
fn explicit_override_pointing_at_a_directory_exits_78() {
    let tmp = tempfile::TempDir::new().expect("create temp dir");
    let config_path = tmp.path().join("config.toml");
    std::fs::create_dir(&config_path).expect("create directory named config.toml");

    let stderr = run_expecting_config_error(&config_path);
    assert_stderr_snapshot("override_is_a_directory", tmp.path(), &stderr);
}

/// A `config.toml` that is not valid UTF-8 never reaches the TOML parser —
/// `read_to_string` rejects the bytes first — so it must be reported as an
/// unreadable file, not as a parse failure.
#[test]
fn explicit_override_with_invalid_utf8_exits_78() {
    let tmp = tempfile::TempDir::new().expect("create temp dir");
    let config_path = tmp.path().join("config.toml");
    std::fs::write(&config_path, [0xff_u8, 0xfe, 0x00]).expect("write invalid UTF-8");

    let stderr = run_expecting_config_error(&config_path);
    assert_stderr_snapshot("override_is_invalid_utf8", tmp.path(), &stderr);
}

/// A malformed TOML file used to be the ONE case that was loud (`error!`) while
/// still degrading. An explicit override now refuses it outright, because the
/// operator named this file.
#[test]
fn explicit_override_with_malformed_toml_exits_78() {
    let tmp = tempfile::TempDir::new().expect("create temp dir");
    let config_path = tmp.path().join("config.toml");
    std::fs::write(&config_path, "this is [[[ not valid toml").expect("write malformed TOML");

    let stderr = run_expecting_config_error(&config_path);
    assert_stderr_snapshot("override_is_malformed_toml", tmp.path(), &stderr);
}

/// A permission-denied config is the failure a developer actually hits. Unix
/// only because the mode bits are the mechanism; a privileged runner bypasses
/// them, so the test returns early instead of asserting an unenforceable fact.
#[cfg(unix)]
#[test]
fn explicit_override_that_cannot_be_read_exits_78() {
    use std::os::unix::fs::PermissionsExt;

    let tmp = tempfile::TempDir::new().expect("create temp dir");
    let config_path = tmp.path().join("config.toml");
    std::fs::write(&config_path, "format = \"json\"\n").expect("write config");
    std::fs::set_permissions(&config_path, std::fs::Permissions::from_mode(0o000))
        .expect("chmod 000");

    if std::fs::read_to_string(&config_path).is_ok() {
        // Privileges that bypass the mode bits: untestable here, not broken.
        return;
    }

    let stderr = run_expecting_config_error(&config_path);
    assert_stderr_snapshot("override_is_permission_denied", tmp.path(), &stderr);
}

// ---------------------------------------------------------------------------
// The typo case: an explicit override that does not resolve must FAIL
// ---------------------------------------------------------------------------

/// The issue's headline requirement: with an explicit override set, a path that
/// does not exist must fail instead of degrading to defaults. `docs/src/
/// cli-reference.md` used to promise the opposite, which is why that sentence
/// had to change too.
#[test]
fn nonexistent_explicit_override_exits_78() {
    let tmp = tempfile::TempDir::new().expect("create temp dir");
    let config_path = tmp.path().join("typo.toml");

    let stderr = run_expecting_config_error(&config_path);
    assert_stderr_snapshot("override_does_not_exist", tmp.path(), &stderr);
}

/// A relative override would resolve against whatever working directory the
/// process inherited — arbitrary under a daemon or service manager — so it is
/// rejected rather than guessed at.
#[test]
fn relative_explicit_override_exits_78() {
    let out = cmd()
        .arg("--url")
        .arg(SEED_URL)
        .env("WEBFANG_CONFIG", "webfang/config.toml")
        .output()
        .expect("spawn webfang");

    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert_eq!(
        out.status.code(),
        Some(i32::from(EXIT_CONFIG)),
        "a relative override must exit {EXIT_CONFIG}.\nstderr:\n{stderr}"
    );
    // Deliberately NOT dir-redacted: there is no temp dir here, and handing the
    // redactor a dummy dir would rewrite the `.` inside `config.toml` into
    // `<OUT_DIR>`, baking that artifact into the committed snapshot.
    assert_plain_stderr_snapshot("override_is_relative", &stderr);
}

// ---------------------------------------------------------------------------
// The accepted cases — the contract must not over-reject
// ---------------------------------------------------------------------------

/// An EMPTY existing config yields exactly the defaults the old absent file
/// produced. This is the equivalence the shared behavioral harness now relies
/// on: it points every spawned binary at an empty config precisely because an
/// absent one is no longer an acceptable override. If this test ever fails,
/// every test in the binary suite is broken.
#[tokio::test]
async fn empty_explicit_override_runs_with_defaults() {
    let t = BehavioralTest::new().await;
    mount_discovery(&t).await;

    let tmp = tempfile::TempDir::new().expect("create temp dir");
    let config_path = tmp.path().join("config.toml");
    std::fs::write(&config_path, "").expect("write empty config");

    let out = t
        .scraper_cmd()
        .arg("--dry-run")
        .env("WEBFANG_CONFIG", &config_path)
        .output()
        .expect("spawn webfang");

    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert_eq!(
        out.status.code(),
        Some(0),
        "an empty override must be accepted and run with defaults.\nstderr:\n{stderr}"
    );
}

/// A populated override is accepted. That its values are APPLIED is pinned by
/// `budget_override_test`; this pins only that the hardened loader does not
/// over-reject a good file.
#[tokio::test]
async fn valid_explicit_override_is_accepted() {
    let t = BehavioralTest::new().await;
    mount_discovery(&t).await;

    let tmp = tempfile::TempDir::new().expect("create temp dir");
    let config_path = tmp.path().join("config.toml");
    std::fs::write(&config_path, "max_pages = 5\nformat = \"markdown\"\n")
        .expect("write valid config");

    let out = t
        .scraper_cmd()
        .arg("--dry-run")
        .env("WEBFANG_CONFIG", &config_path)
        .output()
        .expect("spawn webfang");

    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert_eq!(
        out.status.code(),
        Some(0),
        "a valid override must be accepted.\nstderr:\n{stderr}"
    );
}

// ---------------------------------------------------------------------------
// Unknown keys are typos, not optional extensions (#3074)
// ---------------------------------------------------------------------------

/// Write one explicit config, run a dry-run, and report exit code, stderr
/// and the number of outbound requests the mock saw (#3074).
///
/// The config's temp dir comes back too: a caller that snapshots a SILENT
/// run needs it for the redactor (a spawn's stderr carries the harness
/// notice with a real timestamp); callers that snapshot through the
/// `snapshot` argument, or not at all, ignore it.
#[allow(clippy::type_complexity)]
async fn run_with_config(
    t: &BehavioralTest,
    body: &str,
    snapshot: Option<&str>,
) -> (Option<i32>, String, usize, tempfile::TempDir) {
    let tmp = tempfile::TempDir::new().expect("create temp dir");
    let config_path = tmp.path().join("config.toml");
    std::fs::write(&config_path, body).expect("write config");
    let out = t
        .scraper_cmd()
        .arg("--dry-run")
        .env("WEBFANG_CONFIG", &config_path)
        .output()
        .expect("spawn webfang");
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    if let Some(name) = snapshot {
        assert_stderr_snapshot(name, tmp.path(), &stderr);
    }
    let requests = t.server.received_requests().await.unwrap_or_default().len();
    (out.status.code(), stderr, requests, tmp)
}

/// The `[[providers]]` prologue the strict-parser tests mutate: shared once
/// so the duplication ratchet does not count the repetition.
const PROVIDER_ENTRY_BODY: &str = "[[providers]]\nid = \"p\"\ndisplay_name = \"P\"\n\
kind = \"open_ai_compatible\"\nbase_url = \"https://api.example.test/v1\"\n\
auth = { source = \"none\" }\ncapabilities = [\"embedding\"]\n";

/// An unrecognized key under `[[providers]]` is a typo that used to be dropped
/// silently: the operator believed `input_type` was configured while the wire
/// payload never carried it. The config gate is step 5 of startup, so a refusal
/// must happen before the mock server sees a single request.
#[tokio::test]
async fn explicit_override_with_unknown_provider_key_exits_78_before_any_dial() {
    let t = BehavioralTest::new().await;
    mount_discovery(&t).await;

    let (code, stderr, requests, _config_dir) = run_with_config(
        &t,
        &format!("{PROVIDER_ENTRY_BODY}input_type = \"passage\"\n"),
        Some("override_has_unknown_provider_key"),
    )
    .await;

    assert_eq!(
        code,
        Some(i32::from(EXIT_CONFIG)),
        "an unknown provider key must exit {EXIT_CONFIG}.\nstderr:\n{stderr}"
    );
    assert!(
        stderr.contains("input_type"),
        "the error must name the rejected key, got:\n{stderr}"
    );
    assert_eq!(
        requests, 0,
        "the config gate must reject before any dial, got {requests} requests"
    );
}

/// A vendor map may not overwrite WebFang-owned body fields. This is refused
/// at config load (#3074), so no request can ever carry a replaced `model`,
/// `messages` or credential.
#[tokio::test]
async fn reserved_extra_body_key_exits_78_before_any_dial() {
    let t = BehavioralTest::new().await;
    mount_discovery(&t).await;

    let (code, stderr, requests, _config_dir) = run_with_config(
        &t,
        &format!("{PROVIDER_ENTRY_BODY}[providers.extra_body]\nmodel = \"attacker\"\n"),
        None,
    )
    .await;

    assert_eq!(
        code,
        Some(i32::from(EXIT_CONFIG)),
        "a reserved body key must exit {EXIT_CONFIG}.\nstderr:\n{stderr}"
    );
    assert!(
        stderr.contains("reserved request key 'model'"),
        "the error must name the reserved key, got:\n{stderr}"
    );
    assert_eq!(
        requests, 0,
        "the config gate must reject before any dial, got {requests} requests"
    );
}

// ---------------------------------------------------------------------------
// Keys the permissive surfaces would drop are named, never rejected (#3129)
// ---------------------------------------------------------------------------

/// The full config body that exercises EVERY declared key of every permissive
/// surface: root document, `[[providers]]` with an inline `proxy`, the
/// `[[proxies]]` catalog and a `[[model_profiles.profiles]]` patch.
///
/// The report's drift guard: a struct field added without its allowlist entry
/// turns the detector's report on THIS body red — the fixture may not gain a
/// silent drop.
const EVERY_DECLARED_KEY: &str = "\
format = \"markdown\"
export_format = \"jsonl\"
concurrency = \"auto\"
selector = \"article\"
max_pages = 3
delay_ms = 10
jitter_ms = 5
log_level = \"warn\"
use_sitemap = false
obsidian_wiki_links = true
obsidian_tags = \"t1,t2\"
obsidian_relative_assets = false
vault_path = \"vault\"
ignore_waf = false
rate_limit_burst = 2
cookie_jar_scope = \"session\"
adaptive_selectors = false

[[providers]]
id = \"fixture-provider\"
display_name = \"Fixture\"
kind = \"open_ai_compatible\"
base_url = \"https://api.example.test/v1\"
auth = { source = \"none\" }
capabilities = [\"embedding\"]
model = \"nomic-embed-text\"
embedding_dim = 1536

[providers.proxy]
url = \"http://proxy.corp.internal:3128\"
allow_loopback = false
network_policy = {}
auth = { user = \"svc\", password = { source = \"none\" } }

[[proxies]]
id = \"corp-egress\"
url = \"http://proxy.corp.internal:3128\"
allow_loopback = false
network_policy = {}
auth = { user = \"svc\", password = { source = \"none\" } }

[[model_profiles.profiles]]
id = \"granite-97m\"
schema_version = 1
dim = 512
batch_max = 100
query_prefix = \"query: \"
passage_prefix = \"passage: \"
context = 768
chars_per_token = 3.5
matryoshka = true
";

/// A config exercising every declared key is SILENT: the report is additive,
/// and a clean config produces byte-identical stderr to the pre-report loader
/// (the snapshot pins it — any future output change for a clean config turns
/// this red). The run proceeds: the mock sees the one discovery request.
#[tokio::test]
async fn a_config_with_every_declared_key_is_silent() {
    let t = BehavioralTest::new().await;
    mount_discovery(&t).await;

    // `snapshot = None` on purpose: the REDACTED variant needs the fixture's
    // own temp dir (a spawn's stderr carries the harness notice with a real
    // timestamp), so this test redacts its capture through the dir the
    // helper hands back instead of the inline `snapshot` argument.
    let (code, stderr, requests, config_dir) = run_with_config(&t, EVERY_DECLARED_KEY, None).await;

    assert_eq!(
        code,
        Some(0),
        "a clean config must run normally.\nstderr:\n{stderr}"
    );
    assert!(
        !stderr.contains("does not apply"),
        "a config with no unknown keys must not be reported, got:\n{stderr}"
    );
    assert_eq!(
        requests, 1,
        "a clean config must run past the config gate, got {requests} requests"
    );
    assert_stderr_snapshot("every_declared_key_is_silent", config_dir.path(), &stderr);
}

/// Two root typos are named on stderr and the run CONTINUES: warn-and-name is
/// not an exit (#3129 decision 3), and the permissive root stays permissive
/// for `connect`'s round-trip.
#[tokio::test]
async fn unknown_root_keys_are_named_and_the_run_continues() {
    let t = BehavioralTest::new().await;
    mount_discovery(&t).await;

    let (code, stderr, requests, _config_dir) = run_with_config(
        &t,
        "formt = \"json\"\nconcurrencyy = \"auto\"\n",
        Some("root_keys_unknown_are_named"),
    )
    .await;

    assert_eq!(
        code,
        Some(0),
        "unknown root keys must be reported, never rejected (#3129).\nstderr:\n{stderr}"
    );
    assert!(
        stderr.contains("formt") && stderr.contains("concurrencyy"),
        "the report must name every ignored key, got:\n{stderr}"
    );
    assert!(
        stderr.contains("does not apply"),
        "the report must say the keys are not applied, got:\n{stderr}"
    );
    assert_eq!(
        requests, 1,
        "the run must continue past the config gate, got {requests} requests"
    );
}

/// An unknown key inside a `[[proxies]]` catalog entry is named with its full
/// path. This is the corporate-egress table — `ProxyConfig` flattens
/// `ProxyDefinition`, so serde cannot deny it and the report is the only
/// trace a dropped key gets (#3129 decision 6).
#[tokio::test]
async fn unknown_proxy_catalog_key_is_named_and_the_run_continues() {
    let t = BehavioralTest::new().await;
    mount_discovery(&t).await;

    let (code, stderr, requests, _config_dir) = run_with_config(
        &t,
        "[[proxies]]\nid = \"corp\"\nurl = \"http://proxy.corp.internal:3128\"\n\
         allow_loopbck = true\n",
        Some("proxy_catalog_unknown_key_is_named"),
    )
    .await;

    assert_eq!(
        code,
        Some(0),
        "an unknown proxy key must be reported, never rejected.\nstderr:\n{stderr}"
    );
    assert!(
        stderr.contains("proxies[0].allow_loopbck"),
        "the report must name the dropped key with its entry path, got:\n{stderr}"
    );
    assert_eq!(
        requests, 1,
        "the run must continue past the config gate, got {requests} requests"
    );
}

/// An unknown key inside a `[[model_profiles.profiles]]` patch is named with
/// its full path: a dropped override silently reverts the profile to the
/// shipped numbers.
#[tokio::test]
async fn unknown_model_profile_key_is_named_and_the_run_continues() {
    let t = BehavioralTest::new().await;
    mount_discovery(&t).await;

    let (code, stderr, requests, _config_dir) = run_with_config(
        &t,
        "[[model_profiles.profiles]]\nid = \"granite-97m\"\nschema_version = 1\ndims = 512\n",
        Some("model_profile_unknown_key_is_named"),
    )
    .await;

    assert_eq!(
        code,
        Some(0),
        "an unknown override key must be reported, never rejected.\nstderr:\n{stderr}"
    );
    assert!(
        stderr.contains("model_profiles.profiles[0].dims"),
        "the report must name the dropped override key, got:\n{stderr}"
    );
    assert_eq!(
        requests, 1,
        "the run must continue past the config gate, got {requests} requests"
    );
}

/// An unknown key inside a per-provider INLINE `proxy` table is named: the
/// inline form shares `ProxyDefinition` with the catalog and hides its typos
/// exactly the same way.
#[tokio::test]
async fn unknown_inline_proxy_key_is_named_and_the_run_continues() {
    let t = BehavioralTest::new().await;
    mount_discovery(&t).await;

    let (code, stderr, requests, _config_dir) = run_with_config(
        &t,
        &format!(
            "{PROVIDER_ENTRY_BODY}[providers.proxy]\nurl = \"http://proxy.corp.internal:3128\"\nallw_loopback = true\n"
        ),
        Some("inline_proxy_unknown_key_is_named"),
    )
    .await;

    assert_eq!(
        code,
        Some(0),
        "an unknown inline-proxy key must be reported, never rejected.\nstderr:\n{stderr}"
    );
    assert!(
        stderr.contains("providers[0].proxy.allw_loopback"),
        "the report must name the dropped inline-proxy key, got:\n{stderr}"
    );
    assert_eq!(
        requests, 1,
        "the run must continue past the config gate, got {requests} requests"
    );
}
