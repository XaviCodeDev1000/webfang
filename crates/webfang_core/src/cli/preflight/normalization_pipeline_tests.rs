// ============================================================================
// Phase 3: normalization-pipeline pins (rank-guard pipeline, design D3/D4)
// ============================================================================
use super::config_stages::*;
use super::defaults::stage_defaults;
use super::env_cli_stages::*;
use super::normalization::*;
use super::normalization_tests_support::*;
use super::*;
use crate::cli::config::ConfigDefaults;
use crate::domain::budget::BurstPermits;
use crate::domain::config_value::ConfigSource;

#[test]
fn stage_defaults_seeds_default_sources() {
    let book = stage_defaults()
        .expect("every spec-backed seed resolves against its declared spec default");
    assert_eq!(book.max_pages.source, ConfigSource::Default);
    assert_eq!(book.max_pages.value, 10);
    assert_eq!(book.delay_ms.source, ConfigSource::Default);
}

#[test]
fn stage_config_file_writes_config_file_source() {
    let mut book = stage_defaults()
        .expect("every spec-backed seed resolves against its declared spec default");
    let config = ConfigDefaults {
        max_pages: Some(25),
        ..dummy_config()
    };
    let written = stage_config_file(&mut book, &config).expect("valid config-file values stage");
    assert!(written >= 1);
    assert_eq!(book.max_pages.value, 25);
    assert_eq!(book.max_pages.source, ConfigSource::ConfigFile);
}

#[test]
fn rank_guard_config_file_rejected_over_cli() {
    let mut book = stage_defaults()
        .expect("every spec-backed seed resolves against its declared spec default");
    book.max_pages = crate::domain::config_value::ConfigValue::new(10, ConfigSource::Cli);
    let config = ConfigDefaults {
        max_pages: Some(25),
        ..dummy_config()
    };
    let written = stage_config_file(&mut book, &config).expect("valid config-file values stage");
    assert_eq!(written, 0);
    assert_eq!(book.max_pages.value, 10);
    assert_eq!(book.max_pages.source, ConfigSource::Cli);
}

/// #1813 S1 — the `--adaptive-selectors` capability gate is a step of
/// [`normalize`], not a call in the CLI binary's step list.
///
/// ## Why these two tests are mutually `cfg`-gated
///
/// `normalize` reads the feature state from `cfg!`, which is a
/// compile-time constant, so no runtime argument can make the real pipeline
/// fail in an `--all-features` build. The two lanes therefore each prove
/// something different, and BOTH are non-empty:
///
/// - `#[cfg(not(feature = "adaptive-selectors"))]` (negative lane) — the
///   REJECTION, driving the real `normalize`. This is the test that says
///   "the gate is inside the shared pipeline", not merely that a helper
///   function rejects the same input.
/// - `#[cfg(feature = "adaptive-selectors")]` (`--all-features` lane) —
///   the NON-REGRESSION guard: on a build that HAS the feature, the same
///   `normalize` call with the same request must still succeed, so moving
///   the gate into the pipeline cannot have broken the working case.
///
/// `cargo nextest list -p webfang_core -E 'test(adaptive)'` on each lane is
/// the proof that neither compiles to nothing. The end-to-end CLI proof
/// (real spawned binary, real exit code, zero network requests) lives in
/// `tests/adaptive_selectors_gate_test.rs`.
#[cfg(not(feature = "adaptive-selectors"))]
#[test]
fn normalize_rejects_adaptive_selectors_on_a_non_adaptive_build() {
    let mut args = dummy_args();
    args.crawler.adaptive_selectors = true;

    let err = normalize(&args, &ArgSources::default(), &dummy_config())
        .expect_err("the shared pipeline must reject the capability it cannot honor");
    match err {
        CliExit::ConfigError(msg) => assert!(
            msg.contains("--adaptive-selectors") && msg.contains("`adaptive-selectors`"),
            "normalize's rejection must name the flag and the feature, got: {msg}"
        ),
        other => panic!("expected ConfigError, got: {other:?}"),
    }
}

/// Non-regression guard for the positive lane: with the feature compiled in,
/// `--adaptive-selectors` through the same pipeline must still succeed.
///
/// The assertion is on the pipeline SUCCEEDING, which is the whole point:
/// the flag used to work on this lane and must keep working. `adaptive_selectors`
/// itself is deliberately not asserted on the projected options —
/// `NormalizedConfig::into_crawl_options` has never carried it; it travels
/// via `CrawlOptions::from(Args)` — so pinning it here would pin a
/// projection detail this change did not touch.
#[cfg(feature = "adaptive-selectors")]
#[test]
fn normalize_accepts_adaptive_selectors_on_an_adaptive_build() {
    let mut args = dummy_args();
    args.crawler.adaptive_selectors = true;

    normalize(&args, &ArgSources::default(), &dummy_config())
        .expect("an adaptive build must normalize a --adaptive-selectors request");
}

/// A run that did NOT ask for the capability must never be failed closed by
/// the new pipeline step — in EITHER lane. This one is deliberately not
/// `cfg`-gated, so it is the single test that holds in both.
#[test]
fn normalize_does_not_gate_a_run_that_did_not_request_adaptive_selectors() {
    let args = dummy_args();
    assert!(
        !args.crawler.adaptive_selectors,
        "precondition: the default Args does not request the capability"
    );
    normalize(&args, &ArgSources::default(), &dummy_config())
        .expect("normalize must not fail closed on a default request set");
}

/// Field errors keep their existing precedence over the new capability
/// step. The gate runs LAST inside `normalize` precisely so a run that is
/// already misconfigured reports the misconfiguration it always did.
///
/// `max_pages` is staged only when the provenance map records it — the
/// pipeline is rank-guarded, so an `Args` value with no recorded source is
/// not a staged value and the book keeps its default. Recording the source
/// is what makes this the conflict case it claims to be.
#[test]
fn normalize_reports_field_errors_before_the_capability_gate() {
    let mut args = dummy_args();
    args.crawler.adaptive_selectors = true;
    args.crawler.max_pages = 0;
    let mut sources = ArgSources::default();
    sources.set("max_pages", ConfigSource::Cli);

    let err = normalize(&args, &sources, &dummy_config())
        .expect_err("max_pages 0 must still be rejected");
    match err {
        CliExit::ConfigError(msg) => assert!(
            msg.contains("max_pages must be greater than 0"),
            "the long-standing max_pages error must keep winning, got: {msg}"
        ),
        other => panic!("expected ConfigError, got: {other:?}"),
    }
}

#[test]
fn stage_env_cli_writes_cli_obsidian_tags() {
    let mut book = stage_defaults()
        .expect("every spec-backed seed resolves against its declared spec default");
    let mut args = dummy_args();
    args.obsidian.obsidian_tags = Some(vec!["scraped".into(), "web-dev".into(), "rust".into()]);
    let mut sources = ArgSources::default();
    sources.set("obsidian_tags", ConfigSource::Cli);
    let written = stage_env_cli(&mut book, &args, &sources);
    assert!(written >= 1);
    assert_eq!(book.obsidian_tags.source, ConfigSource::Cli);
    assert_eq!(book.obsidian_tags.value, vec!["scraped", "web-dev", "rust"]);
}
#[test]
fn stage_env_cli_environment_then_cli() {
    let mut book = stage_defaults()
        .expect("every spec-backed seed resolves against its declared spec default");
    let mut args = dummy_args();
    args.crawler.max_pages = 7;
    let mut sources = ArgSources::default();
    sources.set("max_pages", ConfigSource::Environment);
    let written_env = stage_env_cli(&mut book, &args, &sources);
    assert!(written_env >= 1);
    assert_eq!(book.max_pages.source, ConfigSource::Environment);
    // Now CLI outranks Environment even when value equals default
    let mut args2 = dummy_args();
    args2.crawler.max_pages = 10;
    let mut sources2 = ArgSources::default();
    sources2.set("max_pages", ConfigSource::Cli);
    let written_cli = stage_env_cli(&mut book, &args2, &sources2);
    assert!(written_cli >= 1);
    assert_eq!(book.max_pages.value, 10);
    assert_eq!(book.max_pages.source, ConfigSource::Cli);
}

#[test]
fn cross_field_sitemap_url_implies_use_sitemap_from_any_source() {
    // Via config file
    let mut book = stage_defaults()
        .expect("every spec-backed seed resolves against its declared spec default");
    // Simulate sitemap_url coming from config stage then cross-field rule
    book.sitemap_url = crate::domain::config_value::ConfigValue::new(
        Some("https://example.com/sitemap.xml".to_string()),
        ConfigSource::ConfigFile,
    );
    let _ = apply_cross_field_rules(&mut book);
    assert!(
        book.use_sitemap.value,
        "sitemap_url via ConfigFile must imply use_sitemap"
    );
    // Via CLI
    let mut book2 = stage_defaults()
        .expect("every spec-backed seed resolves against its declared spec default");
    book2.sitemap_url = crate::domain::config_value::ConfigValue::new(
        Some("https://example.com/sitemap.xml".to_string()),
        ConfigSource::Cli,
    );
    let _ = apply_cross_field_rules(&mut book2);
    assert!(book2.use_sitemap.value);
    // Via Environment (third covered source)
    let mut book3 = stage_defaults()
        .expect("every spec-backed seed resolves against its declared spec default");
    book3.sitemap_url = crate::domain::config_value::ConfigValue::new(
        Some("https://example.com/sitemap.xml".to_string()),
        ConfigSource::Environment,
    );
    let _ = apply_cross_field_rules(&mut book3);
    assert!(book3.use_sitemap.value);
}
#[test]
fn obsidian_tag_trim_dedup_byte_parity() {
    let mut book = stage_defaults()
        .expect("every spec-backed seed resolves against its declared spec default");
    book.obsidian_tags = crate::domain::config_value::ConfigValue::new(
        vec![
            " rust ".to_string(),
            "rust".to_string(),
            "cargo".to_string(),
            " ".to_string(),
        ],
        ConfigSource::Default,
    );
    let _ = apply_cross_field_rules(&mut book);
    assert_eq!(
        book.obsidian_tags.value,
        vec!["rust".to_string(), "cargo".to_string()]
    );
}
#[test]
fn validate_stage_blocks_invalid_max_pages() {
    let mut book = stage_defaults()
        .expect("every spec-backed seed resolves against its declared spec default");
    book.max_pages = crate::domain::config_value::ConfigValue::new(0, ConfigSource::Cli);
    let err = validate_stage(&book).expect_err("max_pages 0 must fail validation");
    match err {
        CliExit::ConfigError(msg) => assert!(
            msg.contains("max_pages must be greater than 0"),
            "English validation error, got: {msg}"
        ),
        other => panic!("expected ConfigError, got {other:?}"),
    }
}
#[test]
fn into_crawl_options_projection_parity() {
    let book = stage_defaults()
        .expect("every spec-backed seed resolves against its declared spec default");
    let normalized = NormalizedConfig::from_book(book);
    let opts = normalized.into_crawl_options();
    let expected = CrawlOptions::default();
    assert_eq!(opts.crawl.max_pages, expected.crawl.max_pages);
    assert_eq!(opts.crawl.selector, expected.crawl.selector);
    assert_eq!(opts.export.output_format, expected.export.output_format);
}

/// CLI wiring verification (issue #1599, slice 4 — verify first): an
/// explicit `--concurrency 2` must surface as `BudgetOverrides.crawl`
/// through `into_crawl_options` (explicit-wins), so the engine derives
/// its scheduler spawn bound from the override instead of the machine
/// tier. Expected outcome: verification-only, zero CLI diff.
#[test]
fn into_crawl_options_explicit_concurrency_feeds_budget_override() {
    let mut book = stage_defaults()
        .expect("every spec-backed seed resolves against its declared spec default");
    book.concurrency = ConfigValue::new(ConcurrencyConfig::new(2), ConfigSource::Cli);
    let opts = NormalizedConfig::from_book(book).into_crawl_options();
    assert_eq!(
        opts.budget_overrides
            .crawl
            .map(crate::domain::budget::tiers::CrawlConcurrency::get),
        Some(2),
        "explicit --concurrency 2 must reach the engine as a crawl-tier override"
    );
}
/// CLI wiring verification (issue #1599, slice 4): auto concurrency
/// (`None`) stages no crawl-tier override, preserving today's
/// detector-derived behavior exactly.
#[test]
fn into_crawl_options_auto_concurrency_preserves_derived_behavior() {
    let book = stage_defaults()
        .expect("every spec-backed seed resolves against its declared spec default");
    let opts = NormalizedConfig::from_book(book).into_crawl_options();
    assert_eq!(
        opts.budget_overrides.crawl, None,
        "auto concurrency must not stage a crawl-tier override"
    );
}
#[test]
fn stage_budget_overrides_writes_cli_burst() {
    let mut book = stage_defaults()
        .expect("every spec-backed seed resolves against its declared spec default");
    let mut args = dummy_args();
    args.crawler.rate_limit_burst = Some("7".to_string());
    let mut sources = ArgSources::default();
    sources.set("rate_limit_burst", ConfigSource::Cli);
    let written =
        stage_budget_overrides(&mut book, &args, &sources, &dummy_config()).expect("staging ok");
    assert_eq!(written, 1);
    assert_eq!(book.budget_overrides.source, ConfigSource::Cli);
    assert_eq!(
        book.budget_overrides.value.rate_burst,
        BurstPermits::new(7).ok()
    );
}
#[test]
fn stage_budget_overrides_toml_staged_at_config_file_rank_and_cli_outranks() {
    let mut book = stage_defaults()
        .expect("every spec-backed seed resolves against its declared spec default");
    let config = ConfigDefaults {
        rate_limit_burst: Some(4),
        ..dummy_config()
    };
    let no_sources = ArgSources::default();
    let written =
        stage_budget_overrides(&mut book, &dummy_args(), &no_sources, &config).expect("staging ok");
    assert_eq!(written, 1);
    assert_eq!(book.budget_overrides.source, ConfigSource::ConfigFile);
    // CLI outranks the TOML value
    let mut args = dummy_args();
    args.crawler.rate_limit_burst = Some("6".to_string());
    let mut sources = ArgSources::default();
    sources.set("rate_limit_burst", ConfigSource::Cli);
    let written_cli =
        stage_budget_overrides(&mut book, &args, &sources, &config).expect("staging ok");
    assert_eq!(written_cli, 1);
    assert_eq!(book.budget_overrides.source, ConfigSource::Cli);
    assert_eq!(
        book.budget_overrides.value.rate_burst,
        BurstPermits::new(6).ok()
    );
}
/// #3566 phase 2 — every spec-backed seed must equal the default its
/// `OptionSpec` declares. The book is the pipeline's ground truth, so a
/// seed that restates a literal instead of deriving it from the spec is
/// drift waiting to happen (it already happened once: `sitemap_depth`
/// seeded `1` while the spec declared `3`).
#[test]
fn stage_defaults_seeds_match_every_spec_default() {
    use crate::domain::options_spec::{crawler, export};

    let book = stage_defaults()
        .expect("every spec-backed seed resolves against its declared spec default");
    assert_eq!(
        book.max_pages.value as u64,
        crawler::MAX_PAGES
            .default_uint()
            .expect("MAX_PAGES declares a default"),
        "max_pages seed must come from its spec default"
    );
    assert_eq!(
        u64::from(book.max_depth.value),
        crawler::MAX_DEPTH
            .default_uint()
            .expect("MAX_DEPTH declares a default"),
        "max_depth seed must come from its spec default"
    );
    assert_eq!(
        u64::from(book.sitemap_depth.value),
        crawler::SITEMAP_DEPTH
            .default_uint()
            .expect("SITEMAP_DEPTH declares a default"),
        "sitemap_depth seed must come from its spec default"
    );
    assert_eq!(
        book.delay_ms.value,
        crawler::DELAY_MS
            .default_uint()
            .expect("DELAY_MS declares a default"),
        "delay_ms seed must come from its spec default"
    );
    assert_eq!(
        book.jitter_ms.value,
        crawler::JITTER_MS
            .default_uint()
            .expect("JITTER_MS declares a default"),
        "jitter_ms seed must come from its spec default"
    );
    assert_eq!(
        book.timeout_secs.value,
        crawler::TIMEOUT_SECS
            .default_uint()
            .expect("TIMEOUT_SECS declares a default"),
        "timeout_secs seed must come from its spec default"
    );
    assert_eq!(
        book.selector.value,
        crawler::SELECTOR
            .default_str()
            .expect("SELECTOR declares a default"),
        "selector seed must come from its spec default"
    );
    assert_eq!(
        book.output.value.to_str().expect("output seed is UTF-8"),
        export::OUTPUT
            .default_str()
            .expect("OUTPUT declares a default"),
        "output seed must come from its spec default"
    );
}
/// #3566 phase 2 — an unknown config-file `format` token must fail loud
/// (exit 78 naming the field and the token), never degrade to a wildcard
/// default.
#[test]
fn normalize_rejects_an_unknown_config_file_format() {
    let config = ConfigDefaults {
        format: Some("bogus".to_string()),
        ..dummy_config()
    };
    let err = normalize(&dummy_args(), &ArgSources::default(), &config)
        .expect_err("an unknown config-file format must fail loud, not seed Markdown");
    match err {
        CliExit::ConfigError(msg) => assert!(
            msg.contains("format") && msg.contains("bogus"),
            "the error must name the field and the offending token, got: {msg}"
        ),
        other => panic!("expected ConfigError, got: {other:?}"),
    }
}
/// #3566 phase 2 — same fail-loud rule for the config-file
/// `export_format` token.
#[test]
fn normalize_rejects_an_unknown_config_file_export_format() {
    let config = ConfigDefaults {
        export_format: Some("yaml".to_string()),
        ..dummy_config()
    };
    let err = normalize(&dummy_args(), &ArgSources::default(), &config)
        .expect_err("an unknown config-file export_format must fail loud, not seed Jsonl");
    match err {
        CliExit::ConfigError(msg) => assert!(
            msg.contains("export_format") && msg.contains("yaml"),
            "the error must name the field and the offending token, got: {msg}"
        ),
        other => panic!("expected ConfigError, got: {other:?}"),
    }
}

/// Probe preserved from the independent verifier's E2E runs (#3566 phase
/// 2): valid config-file tokens keep staging exactly as before the
/// strict mapping, case-insensitively.
#[test]
fn normalize_accepts_valid_config_file_tokens_case_insensitively() {
    let config = ConfigDefaults {
        format: Some("JSON".to_string()),
        export_format: Some("Vector".to_string()),
        ..dummy_config()
    };
    let normalized = normalize(&dummy_args(), &ArgSources::default(), &config)
        .expect("valid config-file tokens must stage exactly as before");
    assert_eq!(normalized.format.value, crate::OutputFormat::Json);
    assert_eq!(normalized.export_format.value, crate::ExportFormat::Vector);
}
/// Probe preserved from the independent verifier's E2E runs (#3566 phase
/// 2): an empty config-file `format` token fails loud instead of taking
/// the old wildcard default.
#[test]
fn normalize_rejects_an_empty_config_file_format() {
    let config = ConfigDefaults {
        format: Some(String::new()),
        ..dummy_config()
    };
    let err = normalize(&dummy_args(), &ArgSources::default(), &config)
        .expect_err("an empty config-file format must fail loud, not seed Markdown");
    match err {
        CliExit::ConfigError(msg) => assert!(
            msg.contains("format"),
            "the error must name the field, got: {msg}"
        ),
        other => panic!("expected ConfigError, got: {other:?}"),
    }
}
#[test]
fn sitemap_depth_stages_cli_config_file_and_default() {
    let mut cfg = dummy_config();
    cfg.sitemap_depth = Some(2);
    let mut a = dummy_args();
    a.crawler.sitemap_depth = 1;
    let mut s = ArgSources::default();
    s.set("sitemap_depth", ConfigSource::Cli);
    let cli = normalize(&a, &s, &cfg).expect("ok");
    assert_eq!(cli.into_crawl_options().crawl.sitemap_depth, 1);
    let d = dummy_args();
    let e = ArgSources::default();
    let file = normalize(&d, &e, &cfg).expect("ok");
    assert_eq!(file.sitemap_depth.value, 2);
    let plain = normalize(&d, &e, &dummy_config()).expect("ok");
    assert_eq!(plain.sitemap_depth.value, 3);
    let spec = &crate::domain::options_spec::crawler::SITEMAP_DEPTH;
    assert!(spec.parse_uint("256").is_err());
}
