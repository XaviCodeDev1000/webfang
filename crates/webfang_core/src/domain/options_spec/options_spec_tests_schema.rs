use super::{crawler, export, schema_object, BoundError, DefaultValue};
use serde_json::json;

#[test]
fn json_schema_describes_enum_options_with_canonical_variants() {
    let schema = export::EXPORT_FORMAT.json_schema();
    assert_eq!(schema["type"], "string");
    assert_eq!(schema["enum"], json!(["jsonl", "vector", "auto"]));
    assert_eq!(schema["default"], "jsonl");
    assert!(schema["description"].as_str().is_some());
}

#[test]
fn json_schema_encodes_numeric_bounds_from_the_spec() {
    let schema = export::CPU_CORES.json_schema();
    assert_eq!(schema["type"], "integer");
    assert_eq!(schema["minimum"], 1);
    assert!(schema.get("maximum").is_none());

    let ram = export::RAM_BUDGET.json_schema();
    assert_eq!(ram["format"], "byte-size");
    assert_eq!(ram["minimumBytes"], 1);

    // Capped entries advertise both bounds (shared CLI↔MCP caps).
    let depth = crawler::MAX_DEPTH.json_schema();
    assert_eq!(depth["minimum"], 0);
    assert_eq!(depth["maximum"], 10);
    let pages = crawler::MAX_PAGES.json_schema();
    assert_eq!(pages["minimum"], 1);
    assert_eq!(pages["maximum"], 100_000);
}

#[test]
fn json_schema_covers_boolean_path_and_text_kinds() {
    // ELASTIC carries a typed `default: Bool(false)` (issue #948 F4
    // strict) — the advertised schema emits a native JSON boolean, not
    // a string, closing the type-inconsistency drift the bridge
    // previously inherited.
    let elastic = export::ELASTIC.json_schema();
    assert_eq!(elastic["type"], "boolean");
    assert_eq!(elastic["default"], false);
    assert_eq!(elastic["default"], json!(false));

    let output = export::OUTPUT.json_schema();
    assert_eq!(output["type"], "string");

    let vectors = export::OUTPUT_VECTORS.json_schema();
    assert_eq!(vectors["type"], "string");
}

/// Issue #948 F4 drift-killer: integer- and boolean-kind properties must
/// advertise their `default` as a native JSON number/bool, NEVER as a
/// JSON string. The pre-F4 renderer emitted `"default": "2"` for an
/// `integer` kind — inconsistent with `"type": "integer"` and
/// type-strict MCP validators.
#[test]
fn json_schema_emits_native_typed_defaults_for_uint_and_bool() {
    // MAX_PAGES (crawler) is `Uint(10)` — schema must carry `10`-as-number.
    let pages = crawler::MAX_PAGES.json_schema();
    assert_eq!(pages["type"], "integer");
    assert_eq!(
        pages["default"],
        json!(10u64),
        "MAX_PAGES default must be a JSON number, not a string"
    );
    assert!(
        pages["default"].is_number(),
        "MAX_PAGES default must be a JSON number, got: {}",
        pages["default"]
    );

    // MAX_DEPTH (crawler) is `Uint(2)` — same invariant.
    let depth = crawler::MAX_DEPTH.json_schema();
    assert_eq!(depth["type"], "integer");
    assert_eq!(depth["default"], json!(2u64));
    assert!(depth["default"].is_number());

    // Bool entry: DOM_PREPRUNE is `Bool(true)`.
    let dom = crawler::DOM_PREPRUNE.json_schema();
    assert_eq!(dom["type"], "boolean");
    assert_eq!(
        dom["default"],
        json!(true),
        "DOM_PREPRUNE default must be a JSON bool, not a string"
    );
    assert!(dom["default"].is_boolean());

    // Sanity: textual entries (no `default` set) omit `default` from
    // the schema; entries with `default: Some(DefaultValue::Str(...))`
    // emit a JSON string so the CLI parity path stays drift-free.
    let text = crawler::SELECTOR.json_schema();
    assert_eq!(text["type"], "string");
    assert_eq!(text["default"], json!("body"));

    // F4 back-compat: `DefaultValue` `Display` mirrors the canonical
    // CLI string form the args parity tests assert.
    assert_eq!(DefaultValue::Uint(10).to_string(), "10");
    assert_eq!(DefaultValue::Bool(false).to_string(), "false");
    assert_eq!(DefaultValue::Str("jsonl").to_string(), "jsonl");
}

/// Issue #948 F7 drift-killer: `check_bound` returns the typed
/// `BoundError` variants so MCP validators can format the
/// MCP-stable wording without re-comparing the value or re-reading
/// the spec's `NumericPolicy`. The pre-F7 code re-implemented
/// `value < policy.min` / `value > policy.max` in every validator
/// (`params.rs::validate_max_pages`, `validate_max_depth`) — the
/// structured error collapses the duplication.
#[test]
fn check_bound_returns_typed_bound_error_variants() {
    // Below the inclusive minimum: MinViolated carries the bound.
    let err = crawler::MAX_PAGES
        .check_bound(0)
        .expect_err("zero pages is invalid");
    assert!(
        matches!(err, BoundError::MinViolated { min: 1 }),
        "expected MinViolated {{ min: 1 }}, got {err:?}"
    );
    assert_eq!(err.to_string(), "must be at least 1");

    // Above the inclusive cap: MaxViolated carries the cap.
    let err = crawler::MAX_PAGES
        .check_bound(100_001)
        .expect_err("above the cap is invalid");
    assert!(
        matches!(err, BoundError::MaxViolated { max: 100_000 }),
        "expected MaxViolated {{ max: 100000 }}, got {err:?}"
    );
    assert_eq!(err.to_string(), "must be at most 100000");

    // MAX_DEPTH keeps zero valid (seed-only) and caps at 10.
    assert_eq!(crawler::MAX_DEPTH.check_bound(0).expect("seed-only"), 0);
    let err = crawler::MAX_DEPTH
        .check_bound(11)
        .expect_err("above the cap is invalid");
    assert!(matches!(err, BoundError::MaxViolated { max: 10 }));
    assert_eq!(err.to_string(), "must be at most 10");

    // Inclusive boundaries accept (no re-implementation needed).
    assert_eq!(crawler::MAX_PAGES.check_bound(1).expect("min"), 1);
    assert_eq!(
        crawler::MAX_PAGES.check_bound(100_000).expect("cap"),
        100_000
    );

    // Unbounded entries accept any value (policy = None).
    assert_eq!(crawler::DELAY_MS.check_bound(0).expect("unbounded"), 0);
    assert_eq!(
        crawler::DELAY_MS.check_bound(u64::MAX).expect("unbounded"),
        u64::MAX
    );
}

#[test]
fn schema_object_aggregates_the_whole_group_by_id() {
    let obj = schema_object(export::GROUP);
    let entries = obj.as_object().expect("aggregate must be an object");
    assert_eq!(entries.len(), 16);
    for opt in export::GROUP {
        assert!(
            entries.contains_key(opt.id),
            "missing `{}` in aggregate",
            opt.id
        );
    }
    assert_eq!(
        obj["pipeline_output"]["enum"],
        json!(["jsonl", "none"]),
        "PipelineOutputFormat variants must match clap's kebab-case rendering"
    );
    assert_eq!(
        obj["format"]["enum"],
        json!(["markdown", "json", "text"]),
        "OutputFormat variants must match clap's kebab-case rendering"
    );
}
