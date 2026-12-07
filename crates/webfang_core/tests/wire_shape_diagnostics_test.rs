#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

//! #3173 — `show` and `doctor` must name the EFFECTIVE wire shape.
//!
//! The run applies five wire selectors — `extra_body`, `query_extra_body`,
//! `encoding_format`, `response_format_mode`, `max_tokens_parameter` — and no
//! command printed them, so an operator could not tell what a request would
//! carry without reading the config file AND knowing every default. These
//! tests drive the REAL binary (the only surface an operator sees) and pin:
//!
//! - S1 — `show` names the completion provider and both wire shapes;
//! - S2 — `doctor` renders the SAME values AND the same completion provider,
//!   so the two surfaces cannot disagree (the shared renderers live in
//!   `cli/commands/blocks.rs` and `cli/commands/wire_shape.rs`);
//! - S3 — an effective value is reported BY NAME, never a secret one;
//! - S4 (amended, owner decision L4) — every line the pre-slice binary printed
//!   still appears byte for byte, and a provider that declares none of the five
//!   selectors gains NO wire-shape line. The unconditional completion block is
//!   the one intended addition and carries its own snapshot. Two proofs below:
//!   full-byte equality without a completion provider, and strip-the-block
//!   equality with one.
//!
//! No test performs a network hop: every fixture points at the SSRF-blocked
//! literal `10.0.0.1`, which `doctor` refuses locally with exit 70, so its
//! whole output is deterministic.
//!
//! The two pre-slice captures live in `fixtures/pre_slice_output/` and are
//! compiled in with `include_str!`: they are captured OUTPUT (data), not code,
//! so keeping them next to the other fixtures is what they are — and it keeps
//! two printouts of the same provider block out of the duplication metric.

#[path = "common/mod.rs"]
mod common;

use std::{
    path::{Path, PathBuf},
    process::Output,
};
use tempfile::TempDir;

use common::cli_harness::{cmd, redact_nondeterministic};
use insta::assert_snapshot;

// ============================================================================
// Fixtures — built, never pasted: one provider record, five configs
// ============================================================================

/// The one base URL every fixture uses. `10.0.0.1` is a private literal, so the
/// SSRF guard refuses it locally: `doctor` answers without a socket and its
/// whole output stays deterministic.
const UNREACHABLE_BASE_URL: &str = "https://10.0.0.1/v1";

/// One `[[providers]]` record, with `extra` appended as further keys.
fn provider_toml(
    id: &str,
    display_name: &str,
    capabilities: &[&str],
    model: &str,
    extra: &str,
) -> String {
    let caps = capabilities
        .iter()
        .map(|capability| format!("\"{capability}\""))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "[[providers]]\nid = \"{id}\"\ndisplay_name = \"{display_name}\"\n\
         kind = \"open_ai_compatible\"\nbase_url = \"{UNREACHABLE_BASE_URL}\"\n\
         auth = {{ source = \"none\" }}\ncapabilities = [{caps}]\nmodel = \"{model}\"\n\
         {extra}\n"
    )
}

/// The differential fixtures' embedding provider: no selector declared.
fn known_embeddings() -> String {
    provider_toml("known", "Known", &["embedding"], "nomic-embed-text", "")
}

/// The completion provider the differential fixtures add.
fn chat_completions(extra: &str) -> String {
    provider_toml("chat", "Chat", &["completion"], "gpt-test", extra)
}

/// S4 proof A fixture: one embedding provider, no `completion` slot, no
/// selector. `show` had nothing to add to this config before the slice and
/// must still add nothing — full byte equality against the pre-slice capture.
fn config_without_completion() -> String {
    known_embeddings()
}

/// S4 proof B fixture: the same provider plus a `completion` provider that
/// declares none of the five selectors.
fn config_without_selectors() -> String {
    format!("{}\n{}", known_embeddings(), chat_completions(""))
}

/// Every selector at a non-default value, split across the two slots the run
/// uses: the embedding provider owns the embedding-side selectors, the
/// completion provider owns the completion-side ones.
fn config_with_every_selector() -> String {
    let embed = provider_toml(
        "embed",
        "Embed",
        &["embedding"],
        "nomic-embed-text",
        "extra_body = { dimensions = 512, input_type = \"passage\", truncate = \"END\" }\n\
         query_extra_body = { input_type = \"query\" }\nsend_encoding_format = true",
    );
    let chat = chat_completions(
        "response_format_mode = \"none\"\n\
         max_tokens_parameter = \"max_completion_tokens\"",
    );
    format!("{embed}\n{chat}")
}

/// Exactly ONE selector written; the other four must still be named with the
/// value the run will apply, never with the file text (S1).
fn config_with_one_selector() -> String {
    chat_completions("response_format_mode = \"none\"")
}

/// An `extra_body` whose credential-shaped key must report presence only (S3).
/// `sk-t17b-do-not-print` is the leak marker.
fn config_with_a_credential_in_the_body() -> String {
    provider_toml(
        "embed",
        "Embed",
        &["embedding"],
        "nomic-embed-text",
        "extra_body = { api_key = \"sk-t17b-do-not-print\", dimensions = 512 }",
    )
}

// ============================================================================
// Harness — a seeded config and the two diagnostics that read it
// ============================================================================

/// One finished diagnostic run: the bytes it printed, and how it exited.
struct Rendered(Output);

impl Rendered {
    fn stdout(&self) -> String {
        String::from_utf8_lossy(&self.0.stdout).into_owned()
    }

    fn stderr(&self) -> String {
        String::from_utf8_lossy(&self.0.stderr).into_owned()
    }

    fn code(&self) -> Option<i32> {
        self.0.status.code()
    }
}

/// A config file on disk plus the two commands under test.
struct Fixture {
    dir: TempDir,
    config: PathBuf,
}

impl Fixture {
    /// Write `config_toml` into a fresh temp dir (`WEBFANG_CONFIG` target).
    fn seeded(config_toml: &str) -> Self {
        let dir = TempDir::new().expect("temp dir");
        let config = dir.path().join("config.toml");
        std::fs::write(&config, config_toml).expect("write config");
        Self { dir, config }
    }

    /// `webfang show` against this fixture.
    fn show(&self) -> Rendered {
        self.subcommand("show")
    }

    /// `webfang doctor` against this fixture.
    fn doctor(&self) -> Rendered {
        self.subcommand("doctor")
    }

    fn subcommand(&self, name: &str) -> Rendered {
        let output = cmd()
            .arg(name)
            .env("WEBFANG_CONFIG", &self.config)
            .output()
            .expect("run binary");
        Rendered(output)
    }

    /// The fixture directory, for snapshot redaction.
    fn dir(&self) -> &Path {
        self.dir.path()
    }
}

// ============================================================================
// Section slicing — one assertion shape per question
// ============================================================================

/// The wire-shape block: the shared heading plus every following
/// two-space-indented line.
fn wire_shape_block(stdout: &str) -> &str {
    let start = stdout
        .find("Wire shape — ")
        .unwrap_or_else(|| panic!("no wire-shape section in:\n{stdout}"));
    let rest = &stdout[start..];
    let mut end = rest.len();
    for (idx, _) in rest.match_indices('\n') {
        if !rest[idx + 1..].starts_with("  ") {
            end = idx;
            break;
        }
    }
    &rest[..end]
}

/// The wire-shape block that follows `heading` in `stdout`.
///
/// Both surfaces print the block for two different providers, so a test that
/// means "the completion provider's wire shape" has to say which one.
fn wire_shape_block_after<'a>(stdout: &'a str, heading: &str) -> &'a str {
    let tail = stdout
        .split(heading)
        .nth(1)
        .unwrap_or_else(|| panic!("no `{heading}` section in:\n{stdout}"));
    wire_shape_block(tail)
}

/// `doctor`'s completion section. It is the LAST thing the diagnostic prints —
/// after the embeddings verdicts, so those keep reading as one diagnosis — so
/// the section runs to the end of stdout.
fn doctor_completion_section(stdout: &str) -> &str {
    let start = stdout
        .find("=== doctor: completion provider ===")
        .unwrap_or_else(|| panic!("doctor rendered no completion section:\n{stdout}"));
    &stdout[start..]
}

/// Remove doctor's one added section, leaving every pre-slice line in place.
fn without_doctor_completion_section(stdout: &str) -> &str {
    let start = stdout
        .find("\n=== doctor: completion provider ===\n")
        .unwrap_or_else(|| panic!("doctor rendered no completion section:\n{stdout}"));
    &stdout[..start]
}

/// The sections this slice ADDS to `show`: from the first wire-shape heading
/// to the (unchanged) budget section.
fn show_added_sections(stdout: &str) -> String {
    let start = stdout
        .find("Wire shape — ")
        .unwrap_or_else(|| panic!("show rendered no wire shape:\n{stdout}"));
    let end = stdout
        .find("=== show: effective budget ===")
        .unwrap_or_else(|| panic!("show rendered no budget section:\n{stdout}"));
    stdout[start..end].to_string()
}

/// `doctor` adds only the wire shape: the cleaner budget that follows is the
/// pre-slice block, pinned by `show_provider_identity_test`.
fn doctor_added_section(stdout: &str) -> String {
    let start = stdout
        .find("Wire shape — ")
        .unwrap_or_else(|| panic!("doctor rendered no wire shape:\n{stdout}"));
    let end = stdout
        .find("Cleaner budget:")
        .unwrap_or_else(|| panic!("doctor rendered no cleaner budget:\n{stdout}"));
    stdout[start..end].to_string()
}

/// Remove the ONE block this slice adds to `show`, leaving every pre-slice line
/// in place and in order.
///
/// The block runs from its own heading to the (pre-slice) budget heading, so
/// removing that span is the exact statement "the block is the only addition".
fn without_completion_block(stdout: &str) -> String {
    let block_start = stdout
        .find("\n=== show: completion provider ===\n")
        .unwrap_or_else(|| panic!("show rendered no completion block:\n{stdout}"));
    let budget = stdout
        .find("\n=== show: effective budget ===\n")
        .unwrap_or_else(|| panic!("show rendered no budget section:\n{stdout}"));
    assert!(
        block_start < budget,
        "the completion block must precede the budget section:\n{stdout}"
    );
    format!("{}{}", &stdout[..block_start], &stdout[budget..])
}

/// The completion block alone: from its heading to the budget section.
fn completion_block(stdout: &str) -> String {
    let start = stdout
        .find("=== show: completion provider ===")
        .unwrap_or_else(|| panic!("show rendered no completion block:\n{stdout}"));
    let end = stdout
        .find("=== show: effective budget ===")
        .unwrap_or_else(|| panic!("show rendered no budget section:\n{stdout}"));
    stdout[start..end].to_string()
}

// ============================================================================
// S4 — the pre-slice bytes, captured from the binary at a68700c4
//
// Captured TWICE: once with the embedding provider alone and once with a
// completion provider alongside it. The two captures were byte-identical,
// which is itself the fact the amendment is built on — the pre-slice `show`
// did not look at the completion slot at all, so the block it now prints is
// the only line this slice can add.
// ============================================================================

const PRE_SLICE_SHOW_STDOUT: &str = include_str!("fixtures/pre_slice_output/show_stdout.txt");

const PRE_SLICE_DOCTOR_STDOUT: &str = include_str!("fixtures/pre_slice_output/doctor_stdout.txt");

const PRE_SLICE_DOCTOR_STDERR: &str = r#"Error: the embeddings provider 'known' was refused by the SSRF guard: host '10.0.0.1' is a forbidden internal address
"#;

// ============================================================================
// S1 — `show` names the completion provider and its wire shape
// ============================================================================

#[test]
fn show_names_the_completion_provider_and_both_wire_shapes() {
    let fixture = Fixture::seeded(&config_with_every_selector());

    let output = fixture.show();
    let stdout = output.stdout();

    assert_eq!(output.code(), Some(0), "show stdout:\n{stdout}");
    assert!(
        stdout.contains("=== show: completion provider ==="),
        "show must title the completion-provider section, got:\n{stdout}"
    );
    assert!(
        stdout.contains("\n  id: chat\n"),
        "the completion block must name the provider the run would dial, got:\n{stdout}"
    );
    assert_eq!(
        stdout.matches("Wire shape — ").count(),
        2,
        "one wire shape per resolved slot (embeddings + completion), got:\n{stdout}"
    );

    assert_snapshot!(
        "show_wire_shape",
        redact_nondeterministic(fixture.dir(), &show_added_sections(&stdout))
    );
}

/// The completion-side selectors report the completion provider's values, and
/// the block is reached through the same renderer as the embedding one.
#[test]
fn the_completion_block_reports_the_completion_side_values() {
    let fixture = Fixture::seeded(&config_with_every_selector());

    let stdout = fixture.show().stdout();
    let completion = stdout
        .split("=== show: completion provider ===")
        .nth(1)
        .unwrap_or_else(|| panic!("no completion section in:\n{stdout}"));

    assert!(
        completion
            .contains("response_format_mode: none — /chat/completions sends no response_format"),
        "the chat provider disables response_format, got:\n{completion}"
    );
    assert!(
        completion.contains(
            "max_tokens_parameter: max_completion_tokens — the completion budget travels as \
             `max_completion_tokens`"
        ),
        "the chat provider renames the budget key, got:\n{completion}"
    );
    assert!(
        completion.contains("extra_body: not set"),
        "the chat provider flattens nothing, got:\n{completion}"
    );
}

// ============================================================================
// S2 — the two surfaces cannot disagree
// ============================================================================

#[test]
fn show_and_doctor_render_the_same_wire_values() {
    let fixture = Fixture::seeded(&config_with_every_selector());

    let show = fixture.show().stdout();
    let doctor_output = fixture.doctor();
    let doctor = doctor_output.stdout();

    assert_eq!(
        doctor_output.code(),
        Some(70),
        "the SSRF-blocked fixture must be refused locally, stdout:\n{doctor}"
    );

    let from_show = wire_shape_block(&show);
    let from_doctor = wire_shape_block(&doctor);
    for selector in [
        "extra_body",
        "query_extra_body",
        "encoding_format",
        "response_format_mode",
        "max_tokens_parameter",
    ] {
        assert!(
            from_doctor.contains(selector),
            "doctor must name `{selector}`, got:\n{from_doctor}"
        );
    }
    assert_eq!(
        from_show, from_doctor,
        "the two diagnostics must render the same embedding wire shape"
    );

    assert_snapshot!(
        "doctor_wire_shape",
        redact_nondeterministic(fixture.dir(), &doctor_added_section(&doctor))
    );
}

/// A selector the operator never wrote is still reported with the value the
/// run will apply: the section shows the EFFECTIVE value, never the file text.
#[test]
fn every_selector_is_named_even_when_only_one_was_written() {
    let fixture = Fixture::seeded(&config_with_one_selector());

    let stdout = fixture.show().stdout();
    let block = wire_shape_block(&stdout);

    assert!(
        block.contains(
            "max_tokens_parameter: max_tokens — the completion budget travels as \
                        `max_tokens`"
        ),
        "the absent selector must report its DEFAULT, got:\n{block}"
    );
    assert!(
        block.contains("encoding_format: not sent on /embeddings (send_encoding_format = false)"),
        "the absent selector must report what the wire carries, got:\n{block}"
    );
    assert!(
        block.contains("extra_body: not set — nothing is flattened into any request body"),
        "the absent selector must report presence, got:\n{block}"
    );
    assert!(
        block.contains("response_format_mode: none — /chat/completions sends no response_format"),
        "the written selector must report its value, got:\n{block}"
    );
}

// ============================================================================
// S3 — effective values by name, never a secret value
// ============================================================================

/// `extra_body` is operator-authored JSON, so WebFang cannot tell a vendor
/// field from a credential. A credential-shaped key therefore reports presence
/// (`set`) and never the value; a plain vendor key keeps its value, because
/// that is the whole point of reporting the effective body.
#[test]
fn a_credential_shaped_extra_body_value_is_reported_as_presence_only() {
    let fixture = Fixture::seeded(&config_with_a_credential_in_the_body());

    let stdout = fixture.show().stdout();

    assert!(
        !stdout.contains("sk-t17b-do-not-print"),
        "a credential-shaped extra_body value must never be printed, got:\n{stdout}"
    );
    assert!(
        stdout.contains("    api_key: set"),
        "the credential-shaped key must report presence, got:\n{stdout}"
    );
    assert!(
        stdout.contains("    dimensions: 512"),
        "a non-secret vendor field keeps its effective value, got:\n{stdout}"
    );
}

// ============================================================================
// S4 (amended) — two proofs: every pre-slice line survives, one block is added
// ============================================================================

/// S4 proof A — no `completion` slot: byte-for-byte, nothing changed.
#[test]
fn no_completion_provider_keeps_the_pre_slice_show_bytes() {
    let fixture = Fixture::seeded(&config_without_completion());

    let output = fixture.show();
    let stdout = output.stdout();

    assert_eq!(output.code(), Some(0), "show must succeed");
    assert_eq!(
        output.stderr(),
        "",
        "the differential fixture must not warn on stderr"
    );
    assert!(
        !stdout.contains("=== show: completion provider ==="),
        "a config without a completion provider gains no block:\n{stdout}"
    );
    assert_eq!(
        stdout, PRE_SLICE_SHOW_STDOUT,
        "without a completion provider the output is the pre-slice bytes (S4)"
    );
}

/// S4 proof B — a `completion` slot that declares nothing: the block is the
/// only addition, and every pre-slice line survives in place.
#[test]
fn a_completion_provider_without_selectors_adds_only_its_block() {
    let fixture = Fixture::seeded(&config_without_selectors());

    let output = fixture.show();
    let stdout = output.stdout();

    assert_eq!(output.code(), Some(0), "show must succeed");
    assert_eq!(
        stdout.matches("Wire shape — ").count(),
        0,
        "a provider that declares none of the five selectors gains NO \
         wire-shape line (S4, amended):\n{stdout}"
    );
    let block = completion_block(&stdout);
    assert!(
        block.contains("Configured provider:") && block.contains("  id: chat"),
        "the block names the completion provider, got:\n{block}"
    );
    assert_eq!(
        without_completion_block(&stdout),
        PRE_SLICE_SHOW_STDOUT,
        "removing the one added block must leave the pre-slice bytes exactly \
         (S4, amended)"
    );
}

/// The unconditional block is the single intended addition, so it carries its
/// own snapshot — the reviewable record of what an archetypal config gains.
#[test]
fn show_prints_the_completion_block_even_without_selectors() {
    let fixture = Fixture::seeded(&config_without_selectors());

    let stdout = fixture.show().stdout();

    assert!(
        stdout.contains("=== show: completion provider ==="),
        "the completion provider must be named whenever one exists (S1/L4), \
         got:\n{stdout}"
    );
    assert_snapshot!(
        "show_completion_block_without_selectors",
        redact_nondeterministic(fixture.dir(), &completion_block(&stdout))
    );
}

/// S4 proof A for `doctor` — no `completion` slot: byte-for-byte unchanged.
#[test]
fn a_provider_with_no_wire_fields_keeps_the_pre_slice_doctor_bytes() {
    let fixture = Fixture::seeded(&config_without_completion());

    let output = fixture.doctor();

    assert_eq!(
        output.code(),
        Some(70),
        "the SSRF-blocked fixture is refused locally, stderr:\n{}",
        output.stderr()
    );
    assert_eq!(
        output.stderr(),
        PRE_SLICE_DOCTOR_STDERR,
        "doctor's error text must not change for a provider with no wire fields"
    );
    assert_eq!(
        output.stdout(),
        PRE_SLICE_DOCTOR_STDOUT,
        "a provider that declares none of the five selectors must render the \
         pre-slice bytes exactly (S4): the diagnostics are additive"
    );
}

/// S4 proof B for `doctor` — a `completion` slot that declares nothing: the
/// section is the only addition, and it gains no wire-shape line.
#[test]
fn a_completion_provider_adds_only_its_section_to_doctor() {
    let fixture = Fixture::seeded(&config_without_selectors());

    let output = fixture.doctor();
    let stdout = output.stdout();

    assert_eq!(
        output.code(),
        Some(70),
        "the SSRF-blocked fixture is refused locally, stdout:\n{stdout}"
    );
    assert_eq!(
        stdout.matches("Wire shape — ").count(),
        0,
        "a provider that declares none of the five selectors gains NO \
         wire-shape line (S4, amended):\n{stdout}"
    );
    let section = doctor_completion_section(&stdout);
    assert!(
        section.contains("Configured provider:") && section.contains("  id: chat"),
        "doctor's section names the completion provider, got:\n{section}"
    );
    assert_eq!(
        without_doctor_completion_section(&stdout),
        PRE_SLICE_DOCTOR_STDOUT,
        "removing doctor's one added section must leave the pre-slice bytes \
         exactly (S4, amended)"
    );
}

/// The reported gap itself: `doctor` must name the completion provider, in its
/// OWN idiom (a `doctor:` banner, not a copy of `show`'s), so a config that
/// declares one no longer gets silence about it.
#[test]
fn doctor_names_the_completion_provider_in_its_own_idiom() {
    let fixture = Fixture::seeded(&config_without_selectors());

    let stdout = fixture.doctor().stdout();

    assert!(
        stdout.contains("=== doctor: completion provider ==="),
        "doctor must name the completion provider (#3173), got:\n{stdout}"
    );
    assert!(
        !stdout.contains("=== show: completion provider ==="),
        "doctor must keep its own banner, never show's, got:\n{stdout}"
    );
    assert!(
        doctor_completion_section(&stdout).contains("  id: chat"),
        "doctor's section names the provider the run would dial, got:\n{stdout}"
    );
    assert_snapshot!(
        "doctor_completion_block",
        redact_nondeterministic(fixture.dir(), doctor_completion_section(&stdout))
    );
}

/// Two diagnostics, one truth for the completion slot too: the same five
/// selectors, the same values, rendered by the same code.
#[test]
fn doctor_and_show_agree_on_the_completion_wire_shape() {
    let fixture = Fixture::seeded(&config_with_every_selector());

    let show = fixture.show().stdout();
    let doctor = fixture.doctor().stdout();

    let from_show = wire_shape_block_after(&show, "=== show: completion provider ===");
    let from_doctor = wire_shape_block_after(&doctor, "=== doctor: completion provider ===");

    assert!(
        from_doctor.contains("max_completion_tokens"),
        "the completion provider's own values must be reported, got:\n{from_doctor}"
    );
    assert_eq!(
        from_show, from_doctor,
        "show and doctor must render the same completion wire shape"
    );
}
