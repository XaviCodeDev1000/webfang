use super::{
    ai, config_file, crawler, export, obsidian, BoundError, DefaultValue, OptionSpecError,
    CONFIG_FILE_BINDINGS,
};

#[test]
fn every_export_option_has_a_wellformed_identity() {
    for opt in export::GROUP {
        assert!(
            opt.id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c == '_' || c.is_ascii_digit()),
            "id `{}` must be snake_case (clap arg id / MCP property)",
            opt.id
        );
        assert!(
            opt.long
                .chars()
                .all(|c| c.is_ascii_lowercase() || c == '-' || c.is_ascii_digit()),
            "long `{}` must be kebab-case",
            opt.long
        );
    }
    assert_eq!(
        export::GROUP.len(),
        16,
        "export group must cover all ExportArgs fields"
    );
}

#[test]
fn parse_uint_rejects_non_numeric_input_with_exact_message() {
    let err = export::CPU_CORES
        .parse_uint("abc")
        .expect_err("must reject text");
    assert_eq!(err.to_string(), "`abc` is not a valid integer");
}

#[test]
fn parse_uint_rejects_zero_with_exact_message() {
    let err = export::CPU_CORES
        .parse_uint("0")
        .expect_err("zero cores is invalid");
    assert_eq!(err.to_string(), "cpu-cores must be > 0");
}

#[test]
fn parse_uint_accepts_positive_values() {
    assert_eq!(export::CPU_CORES.parse_uint("8").expect("valid"), 8);
    assert_eq!(
        export::BATCH_CONCURRENCY.parse_uint("16").expect("valid"),
        16
    );
}

/// #3434: `--max-retries` carries the documented upper bound of 10
/// (`max retries must be <= 10`). Zero stays valid (single attempt) and
/// the cap is enforced through the spec, so every surface deriving from
/// it inherits the same bound.
#[test]
fn max_retries_enforces_its_documented_upper_bound() {
    assert_eq!(
        crawler::MAX_RETRIES.parse_uint("0").expect("zero is valid"),
        0
    );
    assert_eq!(
        crawler::MAX_RETRIES.parse_uint("10").expect("cap is valid"),
        10
    );
    let err = crawler::MAX_RETRIES
        .parse_uint("11")
        .expect_err("above the cap must be rejected");
    assert_eq!(err.to_string(), "--max-retries must be <= 10");
    let schema = crawler::MAX_RETRIES.json_schema();
    assert_eq!(schema["maximum"], 10, "schema must advertise the cap");
    assert_eq!(schema["minimum"], 0, "zero retries remains valid");
    // PRESERVE: the default is unchanged.
    assert_eq!(crawler::MAX_RETRIES.default, Some(DefaultValue::Uint(3)));
}

/// #3130: the config-file surface is derived from the spec registry.
/// Every spec-backed binding must reference a real group entry (so a spec
/// rename cannot leave a dangling config key), keys are unique, and the
/// config-only set is exactly the documented deferred/structural keys —
/// a new config-only key must be a deliberate registry edit, never drift.
#[test]
fn config_file_bindings_are_derived_from_the_spec_groups() {
    use std::collections::BTreeSet;
    let group_ids: BTreeSet<&str> = export::GROUP
        .iter()
        .chain(crawler::GROUP.iter())
        .chain(obsidian::GROUP.iter())
        .chain(ai::GROUP.iter())
        .chain(super::llm::GROUP.iter())
        .map(|spec| spec.id)
        .collect();

    let mut keys = BTreeSet::new();
    let mut config_only = BTreeSet::new();
    for binding in CONFIG_FILE_BINDINGS {
        assert!(
            keys.insert(binding.key),
            "duplicate config-file key `{}` in the registry",
            binding.key
        );
        match binding.spec {
            Some(spec) => {
                assert!(
                    group_ids.contains(spec.id),
                    "config key `{}` references spec `{}` which belongs to no group",
                    binding.key,
                    spec.id
                );
                // The one documented exception to key == spec.id.
                if binding.key != "vault_path" {
                    assert_eq!(
                        binding.key, spec.id,
                        "config key must equal its spec id (vault_path is the sole exception)"
                    );
                } else {
                    assert_eq!(spec.id, "vault");
                }
            },
            None => {
                config_only.insert(binding.key);
            },
        }
    }
    assert_eq!(
        config_only,
        BTreeSet::from([
            "concurrency",
            "log_level",
            "model_profiles",
            "providers",
            "proxies",
            "rate_limit_burst",
        ]),
        "config-only keys are the documented deferred/structural set"
    );
    // #3432 pin: the adaptive flag's spec backs a config key.
    let adaptive = CONFIG_FILE_BINDINGS
        .iter()
        .find(|b| b.key == "adaptive_selectors")
        .expect("adaptive_selectors must be config-file backed");
    assert_eq!(
        adaptive.spec.map(|s| s.id),
        Some("adaptive_selectors"),
        "the config key must derive from the ADAPTIVE_SELECTORS spec entry"
    );
    assert!(config_file::is_config_file_key("adaptive_selectors"));
    assert!(!config_file::is_config_file_key("adaptive_selector"));
    assert_eq!(
        config_file::root_keys().len(),
        CONFIG_FILE_BINDINGS.len(),
        "the report allowlist derives from the same registry"
    );
}

#[test]
fn memory_size_bound_rejects_zero_with_structured_error() {
    // F7: `check_bound` returns a typed `BoundError`, not the verbose
    // message the CLI path uses. The English wording IS the
    // MCP-stable rendering every MCP validator relies on.
    let err = export::RAM_BUDGET
        .check_bound(0)
        .expect_err("zero budget is invalid");
    assert!(
        matches!(err, BoundError::MinViolated { min: 1 }),
        "expected MinViolated {{ min: 1 }}, got {err:?}"
    );
    assert_eq!(err.to_string(), "must be at least 1");
    assert_eq!(export::RAM_BUDGET.check_bound(2048).expect("valid"), 2048);

    // The CLI path keeps the verbatim message via
    // `parse_uint` (which goes through `OptionSpecError::Bound`).
    // `RAM_BUDGET` is a `MemorySize`, not `Uint`, so the CLI path is
    // `parse_error` instead — we cover the same English wording via
    // `parse_uint` on a `Uint` entry below.
}

#[test]
fn non_integer_kinds_have_no_integer_parser() {
    let err = export::OUTPUT
        .parse_uint("output")
        .expect_err("Path kind has no uint parser");
    assert!(matches!(err, OptionSpecError::UnsupportedKind { .. }));
}

#[test]
fn crawler_group_covers_every_non_deferred_crawler_args_field() {
    assert_eq!(crawler::GROUP.len(), 45);
    for opt in crawler::GROUP {
        assert!(
            opt.id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c == '_' || c.is_ascii_digit()),
            "id `{}` must be snake_case",
            opt.id
        );
    }
}

#[test]
fn feature_gated_entries_mirror_the_compile_time_cfg() {
    // A gate that DECLARES itself must name a real cargo feature, and
    // `active()` must agree with the actual compilation configuration.
    //
    // `CLEAN_AI` left this loop when the `ai` feature was dropped: the cleaner no
    // longer needs ONNX to exist, so `--clean-ai` is ungated and renders in
    // every build. Its capability half has no cargo feature left to name
    // (the `ai` feature is gone): a requested `--clean-ai` whose
    // cleaner wiring failed surfaces at run time as the export flow's
    // ConfigError naming `--embedding-provider` (exit 78).
    let gated: Vec<&'static super::OptionSpec> = crawler::GROUP
        .iter()
        .chain(ai::GROUP.iter())
        .chain(export::GROUP.iter())
        .filter(|s| s.feature_gate.is_some())
        .collect();

    // Derived, not hard-coded: the ungating removed
    // entries from this set, so a fixed list would rot silently. Asserting
    // it is NON-EMPTY is what stops the loop from passing vacuously if a
    // future ungating empties it — that is the one failure mode a
    // derived set cannot report on its own.
    assert!(
        !gated.is_empty(),
        "at least one spec must stay feature-gated; if this set is empty \
         the invariant below would pass without checking anything"
    );

    for opt in gated {
        let gate = opt.feature_gate.expect("filtered to gated entries above");
        // A declared gate must name a REAL feature, and `active()` must
        // mirror the actual compilation configuration for it.
        assert_eq!(
            opt.active(),
            match gate {
                // Same FIXED value as `gate_active`:
                // the `ai` feature no longer exists, so the gate is
                // inactive in EVERY configuration.
                "ai" => false,
                "adaptive-selectors" => cfg!(feature = "adaptive-selectors"),
                other => panic!(
                    "gated spec `{}` names unknown feature `{other}`; \
                     unknown gates must fail closed, and this test is \
                     where that is pinned",
                    opt.id
                ),
            },
            "active() must mirror cfg for gate `{gate}` (spec `{}`)",
            opt.id
        );
    }

    // The NEW contract, asserted rather than assumed: the
    // cleaner is OFFERED without the `ai` cargo feature. This is stronger
    // than the entry's absence from the loop above — it pins both halves,
    // that `clean_ai` declares no gate and that it is therefore active in
    // EVERY configuration. Re-gating `CLEAN_AI` fails HERE, naming the
    // promise it would have broken.
    assert_eq!(
        crawler::CLEAN_AI.feature_gate,
        None,
        "CLEAN_AI must stay ungated: the semantic cleaner \
         needs no ONNX build, so the flag must render in every configuration"
    );
    assert!(
        crawler::CLEAN_AI.active(),
        "an ungated spec is always active, so --clean-ai must be offered in \
         every build"
    );

    // Ungated entries are always active.
    assert!(export::OUTPUT.active());
}

#[test]
fn unknown_feature_gates_fail_closed() {
    let gated = super::OptionSpec {
        feature_gate: Some("not-a-real-feature"),
        ..export::OUTPUT
    };
    assert!(!gated.active());
}

#[test]
fn verbatim_template_renders_byte_exactly_for_migrated_crawler_flags() {
    let parse_err = crawler::MAX_PAGES
        .parse_uint("abc")
        .expect_err("must reject text");
    assert_eq!(
        parse_err.to_string(),
        "'abc' is not a valid number for --max-pages"
    );

    let bound_err = crawler::MAX_PAGES
        .parse_uint("0")
        .expect_err("zero pages is invalid");
    assert_eq!(
        bound_err.to_string(),
        "--max-pages must be >= 1 (0 leaves no pages to scrape)"
    );

    let timeout_parse = crawler::TIMEOUT_SECS.parse_error("xyz");
    assert_eq!(
        timeout_parse.to_string(),
        "'xyz' is not a valid number for --timeout-secs"
    );
}

#[test]
fn metadata_only_numeric_entries_accept_zero_and_any_value() {
    // `policy: None` records "no bound today"; the spec must not invent
    // one, and the schema must not advertise a fabricated minimum.
    assert_eq!(crawler::DELAY_MS.parse_uint("0").expect("unbounded"), 0);
    let schema = crawler::DELAY_MS.json_schema();
    assert_eq!(schema["type"], "integer");
    assert!(
        schema.get("minimum").is_none(),
        "unbounded entries must not fabricate a minimum"
    );
    // Parse failures keep the canonical integer message.
    let err = crawler::DELAY_MS
        .parse_uint("abc")
        .expect_err("must reject text");
    assert_eq!(err.to_string(), "`abc` is not a valid integer");
}

#[test]
fn crawler_max_depth_keeps_zero_valid_and_enforces_the_shared_cap() {
    // 0 = seed-only semantics stay valid; 10 is the inclusive cap
    // shared with the MCP tool schema (#940).
    assert_eq!(crawler::MAX_DEPTH.parse_uint("0").expect("seed-only"), 0);
    assert_eq!(crawler::MAX_DEPTH.parse_uint("10").expect("cap"), 10);
    let err = crawler::MAX_DEPTH
        .parse_uint("11")
        .expect_err("above the shared cap");
    assert_eq!(err.to_string(), "--max-depth must be <= 10");
    // Parse failures keep the canonical integer message.
    let err = crawler::MAX_DEPTH
        .parse_uint("abc")
        .expect_err("must reject text");
    assert_eq!(err.to_string(), "`abc` is not a valid integer");
}

#[test]
fn crawler_max_pages_enforces_the_shared_upper_cap() {
    assert_eq!(crawler::MAX_PAGES.parse_uint("1").expect("min"), 1);
    assert_eq!(
        crawler::MAX_PAGES
            .parse_uint("100000")
            .expect("inclusive cap"),
        100_000
    );
    let err = crawler::MAX_PAGES
        .parse_uint("100001")
        .expect_err("above the shared cap");
    assert_eq!(err.to_string(), "--max-pages must be <= 100000");
}

/// #3566 phase 2 — the strict default accessors resolve exactly the
/// declared defaults and fail loud (naming the option) when a spec entry
/// declares none or a different kind, instead of letting callers
/// substitute a fallback literal.
#[test]
fn strict_default_accessors_resolve_declared_defaults() {
    assert_eq!(crawler::MAX_PAGES.require_uint().expect("declared"), 10);
    assert_eq!(crawler::SITEMAP_DEPTH.require_uint().expect("declared"), 3);
    assert_eq!(crawler::SELECTOR.require_str().expect("declared"), "body");
    assert!(
        !obsidian::OBSIDIAN_WIKI_LINKS
            .require_bool()
            .expect("declared"),
        "OBSIDIAN_WIKI_LINKS declares a false default"
    );
}

#[test]
fn strict_default_accessors_fail_loud_on_missing_or_mismatched_defaults() {
    // USE_SITEMAP declares no default (clap `SetTrue` is not
    // introspectable): the strict read must refuse, not invent `false`.
    let err = crawler::USE_SITEMAP
        .require_bool()
        .expect_err("no default declared");
    assert_eq!(err.to_string(), "option `use_sitemap` declares no default");
    // A string default read as uint names the conflict.
    let err = crawler::SELECTOR
        .require_uint()
        .expect_err("string default is not a uint");
    assert_eq!(
        err.to_string(),
        "option `selector` default has the wrong kind: expected unsigned integer, found string \"body\""
    );
}
