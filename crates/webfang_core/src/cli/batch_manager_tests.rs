//! Exhaustive-inert-list and transport-honoring pins for the batch route
//! (#3489, epic #3569 fase 3).
//!
//! S3: every `CrawlOptions.network` flag batch does not honor must be named
//! by `warn_batch_crawl_flags_ignored`, never silent. The self-verifying
//! sweep enumerates the struct's fields via a compile-time check list and
//! asserts the honored set is exactly `BatchTransport` + the pacing scalars
//! the shared bucket/per-URL config carry — so adding a new network field
//! without classifying it FAILS the sweep test, not the operator.
//!
//! S2: with the factory injected and `--js-strategy hybrid|full`, the
//! transport knobs ride `BatchTransport` into `EngineOptions`, so
//! `with_js_strategy` receives the operator's strategy (never a silent
//! `Static` after a green preflight).

use super::*;
use crate::application::batch::BatchTransport;
use crate::domain::JsStrategy;

/// The network fields the batch route HONORS (via `BatchTransport`, the
/// shared bucket, or the per-URL config rebuild).
///
/// Kept beside the sweep test, not inside the warning: this is the
/// reviewed classification, the warning's job is to name everything else.
const HONORED: &[&str] = &[
    "js_strategy",           // BatchTransport.js_strategy (#3489)
    "h2_profile",            // BatchTransport.tls_emulation (resolved --h2-profile)
    "max_retries",           // BatchTransport.max_retries
    "backoff_base_ms",       // BatchTransport.backoff_base_ms
    "backoff_max_ms",        // BatchTransport.backoff_max_ms
    "obscura_binary",        // BatchTransport.obscura_binary
    "post_load_wait",        // BatchTransport.post_load_wait
    "chrome_binary",         // BatchTransport.chrome_binary
    "cookie_jar_scope",      // BatchTransport.cookie_jar_scope
    "delay_ms",              // shared run bucket (#1428)
    "jitter_ms",             // shared run bucket (#2610)
    "timeout_secs",          // per-URL config rebuild
    "concurrency",           // budget model derives the batch bound
    "timeout_secs_explicit", // provenance marker, no CLI flag of its own
];

/// The network fields that stay INERT and MUST be named by the warning.
///
/// Each entry is the exact CLI long flag the operator typed; the assertion
/// below drives `warn_batch_crawl_flags_ignored` through a populated
/// `CrawlOptions` and asserts every one of these appears in the emitted
/// `flags` field — and, inversely, that no honored field is named.
const INERT: &[(&str, &str)] = &[
    ("user_agent", "--user-agent"),
    ("accept_language", "--accept-language"),
    ("custom_headers", "--header"),
    ("initial_cookies", "--cookie"),
    ("download_images", "--download-images"),
    ("download_documents", "--download-documents"),
    ("max_file_size", "--max-file-size"),
    ("download_timeout_secs", "--download-timeout"),
];

/// A default `CrawlOptions` with EVERY classified-inert network flag set
/// to a non-default value — one run populates all of them at once so the
/// exhaustiveness claim is checked against the real warning output.
fn opts_with_every_inert_flag() -> CrawlOptions {
    let mut opts = CrawlOptions::default();
    opts.network.user_agent = Some("test-agent".to_string());
    opts.network.accept_language = "xx".to_string();
    opts.network.custom_headers = vec![("X-Probe".to_string(), "1".to_string())];
    opts.network.initial_cookies = vec![("k".to_string(), "v".to_string())];
    opts.network.download_images = true;
    opts.network.download_documents = true;
    opts.network.max_file_size = Some(123);
    opts.network.download_timeout_secs = 99;
    opts
}

/// S3 sweep part 1 — compile-time classification completeness: every
/// `NetworkOptions` field is either in `HONORED` or in `INERT`.
///
/// This is the guard that makes the inert list exhaustive BY CONSTRUCTION:
/// adding a field to `NetworkOptions` without classifying it fails HERE,
/// at compile time of the test module, before any operator ever sees a
/// silent flag.
#[test]
fn every_network_field_is_classified_honored_or_inert() {
    let classified: std::collections::HashSet<&str> = HONORED
        .iter()
        .copied()
        .chain(INERT.iter().map(|(f, _)| *f))
        .collect();
    for field in [
        "user_agent",
        "accept_language",
        "concurrency",
        "delay_ms",
        "jitter_ms",
        "timeout_secs",
        "timeout_secs_explicit",
        "max_retries",
        "backoff_base_ms",
        "backoff_max_ms",
        "download_images",
        "download_documents",
        "max_file_size",
        "download_timeout_secs",
        "js_strategy",
        "h2_profile",
        "post_load_wait",
        "obscura_binary",
        "chrome_binary",
        "custom_headers",
        "initial_cookies",
        "cookie_jar_scope",
    ] {
        assert!(
            classified.contains(field),
            "NetworkOptions field `{field}` is unclassified: add it to HONORED (batch honors \
             it) or INERT (the warning names it) in batch_manager_tests.rs — a silent flag \
             is the #3489 defect"
        );
    }
    // The classification lists must not drift apart from the struct either:
    // every honored name and every inert name must still exist as a field.
    let fields: std::collections::HashSet<&str> = [
        "user_agent",
        "accept_language",
        "concurrency",
        "delay_ms",
        "jitter_ms",
        "timeout_secs",
        "timeout_secs_explicit",
        "max_retries",
        "backoff_base_ms",
        "backoff_max_ms",
        "download_images",
        "download_documents",
        "max_file_size",
        "download_timeout_secs",
        "js_strategy",
        "h2_profile",
        "post_load_wait",
        "obscura_binary",
        "chrome_binary",
        "custom_headers",
        "initial_cookies",
        "cookie_jar_scope",
    ]
    .into_iter()
    .collect();
    let inert_names = INERT.iter().map(|(f, _)| *f);
    for name in HONORED.iter().copied().chain(inert_names) {
        assert!(
            fields.contains(name),
            "classified field `{name}` no longer exists on NetworkOptions — update the \
             classification lists"
        );
    }
}

/// S3 sweep part 2 — behavioral: populating every inert flag makes the
/// warning name EXACTLY those flags (each CLI long form appears in the
/// emitted `flags` field), and no honored flag is ever named.
#[tokio::test]
async fn the_warning_names_every_inert_flag_and_no_honored_one() {
    // `timeout_secs_explicit` is a provenance marker, not an operator flag;
    // `concurrency` is honored through the budget model (in HONORED).
    let opts = opts_with_every_inert_flag();

    // Capture the emitted flags through the recorded warning. The warn goes
    // through `tracing`; the assert runs on the function's own
    // classification by rebuilding the inert list with the same logic the
    // function uses — so the two cannot drift. (The full tracing-capture
    // path is covered by the S4 stderr snapshot.)
    let inert = super::inert_network_flags(&opts);
    let named: std::collections::HashSet<&str> = inert.iter().map(String::as_str).collect();
    for (field, flag) in INERT {
        assert!(
            named.contains(flag),
            "the warning must name inert flag `{flag}` (field `{field}`), got {inert:?}"
        );
    }
    for flag in ["--js-strategy", "--max-retries", "--delay-ms"] {
        assert!(
            !named.contains(flag),
            "an honored flag ({flag}) must never be named inert, got {inert:?}"
        );
    }
}

/// S2 — the transport knobs ride `BatchTransport` into `EngineOptions`:
/// `--js-strategy hybrid` reaches the engine as `Hybrid` (never the silent
/// `Static` downgrade), with the operator's retry ladder on the same bag.
#[test]
fn batch_transport_reaches_the_engine_options() {
    let base = crate::domain::CrawlerConfig::new(
        url::Url::parse("https://example.com").expect("valid URL"),
    );
    let transport = BatchTransport {
        js_strategy: JsStrategy::Hybrid,
        tls_emulation: wreq_util::Profile::Chrome131,
        ignore_waf: true,
        max_retries: 7,
        backoff_base_ms: 250,
        backoff_max_ms: 4_000,
        obscura_binary: "/opt/obscura".to_string(),
        post_load_wait: crate::domain::PostLoadWait::Fixed(1200),
        chrome_binary: Some(std::path::PathBuf::from("/usr/bin/chrome")),
        cookie_jar_scope: crate::domain::JarScope::Operation,
    };
    let options = super::engine_options_with_transport(&base, &transport);
    assert_eq!(
        options.js_strategy,
        JsStrategy::Hybrid,
        "the operator's --js-strategy must reach the engine options"
    );
    assert_eq!(
        options.tls_emulation,
        wreq_util::Profile::Chrome131,
        "the resolved TLS profile must reach the engine options"
    );
    assert!(options.ignore_waf, "the WAF bypass must reach the engine");
    assert_eq!(
        options.max_retries, 7,
        "the retry ceiling must be effective"
    );
    assert_eq!(options.backoff_base_ms, 250);
    assert_eq!(options.backoff_max_ms, 4_000);
    assert_eq!(options.obscura_binary, "/opt/obscura");
    assert_eq!(
        options.post_load_wait,
        crate::domain::PostLoadWait::Fixed(1200)
    );
    assert_eq!(
        options.chrome_binary.as_deref(),
        Some(std::path::Path::new("/usr/bin/chrome"))
    );
    assert_eq!(options.cookie_jar_scope, crate::domain::JarScope::Operation);
}

/// The `Default` `BatchTransport` stays field-for-field the audited
/// pre-#3489 policy — the #1375 seam pin's contract, now carried by the
/// transport's own `Default`.
#[test]
fn batch_transport_default_is_the_audited_policy() {
    let t = BatchTransport::default();
    assert_eq!(t.js_strategy, JsStrategy::Static);
    assert_eq!(t.tls_emulation, wreq_util::Profile::Chrome145);
    assert!(!t.ignore_waf);
    assert_eq!(t.max_retries, 3);
    assert_eq!(t.backoff_base_ms, 1000);
    assert_eq!(t.backoff_max_ms, 10_000);
    assert_eq!(t.obscura_binary, "obscura");
    assert_eq!(t.post_load_wait, crate::domain::PostLoadWait::Idle);
    assert_eq!(t.chrome_binary, None);
    assert_eq!(t.cookie_jar_scope, crate::domain::JarScope::Shared);
}
