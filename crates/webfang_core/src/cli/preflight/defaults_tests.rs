//! Strict-seed helper tests (#3566 phase 2): a default that cannot
//! resolve against its spec fails loud with `CliExit::ConfigError`
//! naming the field and the conflicting values — never a silent
//! fallback and never a panic.
use super::defaults::*;
use super::*;
use crate::domain::options_spec::{DefaultValue, OptionSpec, ValueKind};
use crate::{ExportFormat, OutputFormat};

fn fixture(id: &'static str, default: Option<DefaultValue>) -> OptionSpec {
    OptionSpec {
        id,
        long: id,
        short: None,
        aliases: &[],
        visible_aliases: &[],
        value_name: "FIXTURE",
        env: None,
        default,
        nullable: false,
        description_override: None,
        help: "fixture option",
        heading: None,
        kind: ValueKind::Text,
        feature_gate: None,
        value_delimiter: None,
    }
}

fn config_error_msg(err: CliExit) -> String {
    match err {
        CliExit::ConfigError(msg) => msg,
        other => panic!("expected ConfigError, got: {other:?}"),
    }
}

#[test]
fn require_u64_names_the_field_when_no_default_is_declared() {
    let err = require_u64(&fixture("fixture_missing", None)).expect_err("no default declared");
    let msg = config_error_msg(err);
    assert!(
        msg.contains("fixture_missing") && msg.contains("declares no default"),
        "the error must name the field and the missing default, got: {msg}"
    );
}

#[test]
fn require_u64_names_the_conflict_on_a_kind_mismatch() {
    let spec = fixture("fixture_wrong_kind", Some(DefaultValue::Str("bogus")));
    let err = require_u64(&spec).expect_err("string default is not a uint");
    let msg = config_error_msg(err);
    assert!(
        msg.contains("fixture_wrong_kind")
            && msg.contains("expected unsigned integer")
            && msg.contains("bogus"),
        "the error must name the field, the expected kind and the found value, got: {msg}"
    );
}

#[test]
fn require_bool_names_the_conflict_on_a_kind_mismatch() {
    let spec = fixture("fixture_bool", Some(DefaultValue::Uint(3)));
    let err = require_bool(&spec).expect_err("uint default is not a bool");
    let msg = config_error_msg(err);
    assert!(
        msg.contains("fixture_bool")
            && msg.contains("expected boolean")
            && msg.contains("unsigned integer 3"),
        "the error must name the field, the expected kind and the found value, got: {msg}"
    );
}

#[test]
fn require_u8_fails_loud_on_overflow_instead_of_truncating() {
    let spec = fixture("max_depth_fixture", Some(DefaultValue::Uint(300)));
    let err = require_u8(&spec).expect_err("300 does not fit in u8");
    let msg = config_error_msg(err);
    assert!(
        msg.contains("max_depth_fixture") && msg.contains("300") && msg.contains("u8"),
        "the error must name the field, the value and the target width, got: {msg}"
    );
}

#[test]
fn require_u8_accepts_an_in_range_default() {
    let spec = fixture("fixture_u8", Some(DefaultValue::Uint(3)));
    assert_eq!(require_u8(&spec).expect("3 fits in u8"), 3);
}

#[test]
fn output_format_tokens_map_exhaustively_and_case_insensitively() {
    assert_eq!(
        output_format_from_token("markdown", "format").expect("markdown token"),
        OutputFormat::Markdown
    );
    assert_eq!(
        output_format_from_token("JSON", "format").expect("json token"),
        OutputFormat::Json
    );
    assert_eq!(
        output_format_from_token("text", "format").expect("text token"),
        OutputFormat::Text
    );
}

#[test]
fn output_format_unknown_token_names_field_and_token() {
    let err = output_format_from_token("bogus", "format").expect_err("bogus must fail loud");
    let msg = config_error_msg(err);
    assert!(
        msg.contains("format") && msg.contains("bogus") && msg.contains("markdown"),
        "the error must name the field, the token and the valid set, got: {msg}"
    );
}

#[test]
fn export_format_tokens_map_through_the_domain_parser() {
    assert_eq!(
        export_format_from_token("jsonl", "export_format").expect("jsonl token"),
        ExportFormat::Jsonl
    );
    assert_eq!(
        export_format_from_token("Vector", "export_format").expect("vector token"),
        ExportFormat::Vector
    );
    assert_eq!(
        export_format_from_token("auto", "export_format").expect("auto token"),
        ExportFormat::Auto
    );
}

#[test]
fn export_format_unknown_token_names_field_and_token() {
    let err = export_format_from_token("yaml", "export_format").expect_err("yaml must fail loud");
    let msg = config_error_msg(err);
    assert!(
        msg.contains("export_format") && msg.contains("yaml"),
        "the error must name the field and the token, got: {msg}"
    );
}
