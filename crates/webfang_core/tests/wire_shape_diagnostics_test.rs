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

#[path = "common/mod.rs"]
mod common;

use std::path::{Path, PathBuf};
use std::process::Output;
use tempfile::TempDir;

use common::cli_harness::{cmd, redact_nondeterministic};
use insta::assert_snapshot;

/// The first differential fixture: one embedding provider, no `completion`
/// slot, no wire selector (S4 proof A).
///
/// `show` had nothing to add to this config before the slice and must still add
/// nothing: full byte equality against the pre-slice capture.
const NO_COMPLETION_PROVIDER_TOML: &str = r#"[[providers]]
id = "known"
display_name = "Known"
kind = "open_ai_compatible"
base_url = "https://10.0.0.1/v1"
auth = { source = "none" }
capabilities = ["embedding"]
model = "nomic-embed-text"
"#;

/// The second differential fixture: the same provider plus a `completion`
/// provider that declares none of the five selectors (S4 proof B).
///
/// Here the slice legitimately adds ONE block (S1). The proof is structural:
/// remove that block and the remainder must equal the pre-slice bytes, and no
/// wire-shape line may appear for a provider that declares nothing.
const NO_WIRE_FIELDS_TOML: &str = r#"[[providers]]
id = "known"
display_name = "Known"
kind = "open_ai_compatible"
base_url = "https://10.0.0.1/v1"
auth = { source = "none" }
capabilities = ["embedding"]
model = "nomic-embed-text"

[[providers]]
id = "chat"
display_name = "Chat"
kind = "open_ai_compatible"
base_url = "https://10.0.0.1/v1"
auth = { source = "none" }
capabilities = ["completion"]
model = "gpt-test"
"#;

/// Every selector at a non-default value, split across the two slots the run
/// uses: the embedding provider owns the embedding-side selectors, the
/// completion provider owns the completion-side ones.
const WIRE_CONFIGURED_TOML: &str = r#"[[providers]]
id = "embed"
display_name = "Embed"
kind = "open_ai_compatible"
base_url = "https://10.0.0.1/v1"
auth = { source = "none" }
capabilities = ["embedding"]
model = "nomic-embed-text"
extra_body = { dimensions = 512, input_type = "passage", truncate = "END" }
query_extra_body = { input_type = "query" }
send_encoding_format = true

[[providers]]
id = "chat"
display_name = "Chat"
kind = "open_ai_compatible"
base_url = "https://10.0.0.1/v1"
auth = { source = "none" }
capabilities = ["completion"]
model = "gpt-test"
response_format_mode = "none"
max_tokens_parameter = "max_completion_tokens"
"#;

/// Exactly ONE selector written; the other four must still be named with the
/// value the run will apply, never with the file text (S1).
const ONE_SELECTOR_TOML: &str = r#"[[providers]]
id = "chat"
display_name = "Chat"
kind = "open_ai_compatible"
base_url = "https://10.0.0.1/v1"
auth = { source = "none" }
capabilities = ["completion"]
model = "gpt-test"
response_format_mode = "none"
"#;

/// An `extra_body` whose credential-shaped key must report presence only (S3).
/// `sk-t17b-do-not-print` is the leak marker.
const CREDENTIAL_EXTRA_BODY_TOML: &str = r#"[[providers]]
id = "embed"
display_name = "Embed"
kind = "open_ai_compatible"
base_url = "https://10.0.0.1/v1"
auth = { source = "none" }
capabilities = ["embedding"]
model = "nomic-embed-text"
extra_body = { api_key = "sk-t17b-do-not-print", dimensions = 512 }
"#;

/// Temp dir + `config.toml` seeded with `contents`. Returned so the dir
/// outlives the assertions.
fn seeded_config(contents: &str) -> (TempDir, PathBuf) {
    let dir = TempDir::new().expect("temp dir");
    let config = dir.path().join("config.toml");
    std::fs::write(&config, contents).expect("write config");
    (dir, config)
}

/// Run the real `webfang` binary with `args` under `WEBFANG_CONFIG=config`.
fn run(args: &[&str], config: &Path) -> Output {
    cmd()
        .args(args)
        .env("WEBFANG_CONFIG", config)
        .output()
        .expect("run binary")
}

fn stdout_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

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

// ============================================================================
// S4 — the pre-slice bytes, captured from the binary at a68700c4
//
// Captured TWICE: once with the embedding provider alone and once with a
// completion provider alongside it. The two captures were byte-identical,
// which is itself the fact the amendment is built on — the pre-slice `show`
// did not look at the completion slot at all, so the block it now prints is
// the only line this slice can add.
// ============================================================================

const PRE_SLICE_SHOW_STDOUT: &str = r#"
=== show: effective embeddings provider ===

Proxy: not used — the HTTP_PROXY/HTTPS_PROXY/ALL_PROXY environment is ignored by design;
  egress is direct and the SSRF guard always resolves the real destination (#2500).
(origin: config default — first provider with the 'embedding' capability)
Configured provider:
  id: known
  display_name: Known
  kind: OpenAiCompatible
  base_url: https://10.0.0.1/v1
  capabilities: ["Embedding"]
  model: nomic-embed-text (declared in the config)
  allow_loopback: false (provider network policy: loopback blocked by default)
  network_policy: restricted (public endpoints only, with SSRF guard)
  auth: none
  declared dim: not declared in the config — the endpoint fixes it on each request

=== show: effective budget ===

max_chars: 98304
  origin: profile (default granite-97m, derived from context x chars_per_token)
threshold: 0.3
  origin: spec default

=== show: historical model-profile metadata (ADR-0004 step 4) ===

These profiles are not the identity of the run: no endpoint is dialed from them.
The default profile's character budget now governs the cleaner and the completion guard.
profile: granite-97m (repo-verified)
  citation: docs/adr/README.md § "Granite embedding profile dimensions"; tag `onnx-tree/pre-step5` (commit 38ab6a31): AiModel::embedding_dim (384/768), AiModel::output_dim (384); crates/webfang_core/src/domain/options_spec/ai.rs:158 (DEFAULT_MAX_CHARS = 32_768 * 3); crates/webfang_core/src/domain/options_spec/ai.rs:148 (DEFAULT_CHARS_PER_TOKEN)
  schema_version: 1
  dim (native): 384
  output_dim (effective in vault): 384
  context: 32768 tokens
  chars_per_token: 3
  derived budget (context × chars_per_token): 98304 characters
profile: granite-311m (repo-verified)
  citation: docs/adr/README.md § "Granite embedding profile dimensions"; tag `onnx-tree/pre-step5` (commit 38ab6a31): AiModel::embedding_dim (384/768), AiModel::output_dim (384); crates/webfang_core/src/domain/options_spec/ai.rs:158 (DEFAULT_MAX_CHARS = 32_768 * 3); crates/webfang_core/src/domain/options_spec/ai.rs:148 (DEFAULT_CHARS_PER_TOKEN)
  schema_version: 1
  dim (native): 768
  output_dim (effective in vault): 384
  context: 32768 tokens
  chars_per_token: 3
  derived budget (context × chars_per_token): 98304 characters
Note: the character budget above is the one the cleaner enforces when no
--max-chars was chosen; the vault dimension is a separate concern.

Notes:
  - The historical metadata section is all that remains of the model
    profiles: no run consumes them (ADR-0004 step 6 retired the local runtime).
  - No value comes from models.dev: the numbers come from the repo (profile.citation).
"#;

const PRE_SLICE_DOCTOR_STDOUT: &str = r#"
=== doctor: embeddings path ===

Proxy: not used — the HTTP_PROXY/HTTPS_PROXY/ALL_PROXY environment is ignored by design;
  egress is direct and the SSRF guard always resolves the real destination (#2500).

(origin: config default — first provider with the 'embedding' capability)
Configured provider:
  id: known
  display_name: Known
  kind: OpenAiCompatible
  base_url: https://10.0.0.1/v1
  capabilities: ["Embedding"]
  model: nomic-embed-text (declared in the config)
  allow_loopback: false (provider network policy: loopback blocked by default)
  network_policy: restricted (public endpoints only, with SSRF guard)
  auth: none
  declared dim: not declared in the config — the endpoint fixes it on each request

Cleaner budget:
  --max-chars (or WEBFANG_MAX_CHARS): 98304 (profile (default granite-97m))
  relevance threshold: 0.3 (spec default)


Historical model-profile metadata (ADR-0004 step 4):

These profiles are not the identity of the run: no endpoint is dialed from them.
The default profile's character budget now governs the cleaner and the completion guard.
profile: granite-97m (repo-verified)
  citation: docs/adr/README.md § "Granite embedding profile dimensions"; tag `onnx-tree/pre-step5` (commit 38ab6a31): AiModel::embedding_dim (384/768), AiModel::output_dim (384); crates/webfang_core/src/domain/options_spec/ai.rs:158 (DEFAULT_MAX_CHARS = 32_768 * 3); crates/webfang_core/src/domain/options_spec/ai.rs:148 (DEFAULT_CHARS_PER_TOKEN)
  schema_version: 1
  dim (native): 384
  output_dim (effective in vault): 384
  context: 32768 tokens
  chars_per_token: 3
  derived budget (context × chars_per_token): 98304 characters
profile: granite-311m (repo-verified)
  citation: docs/adr/README.md § "Granite embedding profile dimensions"; tag `onnx-tree/pre-step5` (commit 38ab6a31): AiModel::embedding_dim (384/768), AiModel::output_dim (384); crates/webfang_core/src/domain/options_spec/ai.rs:158 (DEFAULT_MAX_CHARS = 32_768 * 3); crates/webfang_core/src/domain/options_spec/ai.rs:148 (DEFAULT_CHARS_PER_TOKEN)
  schema_version: 1
  dim (native): 768
  output_dim (effective in vault): 384
  context: 32768 tokens
  chars_per_token: 3
  derived budget (context × chars_per_token): 98304 characters
Note: the character budget above is the one the cleaner enforces when no
--max-chars was chosen; the vault dimension is a separate concern.
Credential: none (anonymous endpoint by design)
Connection: refused by the SSRF guard — forbidden internal host '10.0.0.1'
"#;

const PRE_SLICE_DOCTOR_STDERR: &str = r#"Error: the embeddings provider 'known' was refused by the SSRF guard: host '10.0.0.1' is a forbidden internal address
"#;
// ============================================================================
// S1 — `show` names the completion provider and its wire shape
// ============================================================================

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

#[test]
fn show_names_the_completion_provider_and_both_wire_shapes() {
    let (dir, config) = seeded_config(WIRE_CONFIGURED_TOML);

    let output = run(&["show"], &config);
    let stdout = stdout_of(&output);

    assert_eq!(output.status.code(), Some(0), "show stdout:\n{stdout}");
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
        redact_nondeterministic(dir.path(), &show_added_sections(&stdout))
    );
}

/// The completion-side selectors report the completion provider's values, and
/// the block is reached through the same renderer as the embedding one.
#[test]
fn the_completion_block_reports_the_completion_side_values() {
    let (_dir, config) = seeded_config(WIRE_CONFIGURED_TOML);

    let stdout = stdout_of(&run(&["show"], &config));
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
    let (dir, config) = seeded_config(WIRE_CONFIGURED_TOML);

    let show = stdout_of(&run(&["show"], &config));
    let doctor_output = run(&["doctor"], &config);
    let doctor = stdout_of(&doctor_output);

    assert_eq!(
        doctor_output.status.code(),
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
        redact_nondeterministic(dir.path(), &doctor_added_section(&doctor))
    );
}

/// A selector the operator never wrote is still reported with the value the
/// run will apply: the section shows the EFFECTIVE value, never the file text.
#[test]
fn every_selector_is_named_even_when_only_one_was_written() {
    let (_dir, config) = seeded_config(ONE_SELECTOR_TOML);

    let stdout = stdout_of(&run(&["show"], &config));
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
    let (_dir, config) = seeded_config(CREDENTIAL_EXTRA_BODY_TOML);

    let stdout = stdout_of(&run(&["show"], &config));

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
// S4 — a provider with no wire fields is byte-identical to the pre-slice run
// ============================================================================

/// S4 proof A — no `completion` slot: byte-for-byte, nothing changed.
#[test]
fn no_completion_provider_keeps_the_pre_slice_show_bytes() {
    let (_dir, config) = seeded_config(NO_COMPLETION_PROVIDER_TOML);

    let output = run(&["show"], &config);
    let stdout = stdout_of(&output);

    assert_eq!(output.status.code(), Some(0), "show must succeed");
    assert_eq!(
        stderr_of(&output),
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
    let (_dir, config) = seeded_config(NO_WIRE_FIELDS_TOML);

    let output = run(&["show"], &config);
    let stdout = stdout_of(&output);

    assert_eq!(output.status.code(), Some(0), "show must succeed");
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
    let (dir, config) = seeded_config(NO_WIRE_FIELDS_TOML);

    let stdout = stdout_of(&run(&["show"], &config));

    assert!(
        stdout.contains("=== show: completion provider ==="),
        "the completion provider must be named whenever one exists (S1/L4), \
         got:\n{stdout}"
    );
    assert_snapshot!(
        "show_completion_block_without_selectors",
        redact_nondeterministic(dir.path(), &completion_block(&stdout))
    );
}

/// S4 proof A for `doctor` — no `completion` slot: byte-for-byte unchanged.
#[test]
fn a_provider_with_no_wire_fields_keeps_the_pre_slice_doctor_bytes() {
    let (_dir, config) = seeded_config(NO_COMPLETION_PROVIDER_TOML);

    let output = run(&["doctor"], &config);

    assert_eq!(
        output.status.code(),
        Some(70),
        "the SSRF-blocked fixture is refused locally, stderr:\n{}",
        stderr_of(&output)
    );
    assert_eq!(
        stderr_of(&output),
        PRE_SLICE_DOCTOR_STDERR,
        "doctor's error text must not change for a provider with no wire fields"
    );
    assert_eq!(
        stdout_of(&output),
        PRE_SLICE_DOCTOR_STDOUT,
        "a provider that declares none of the five selectors must render the \
         pre-slice bytes exactly (S4): the diagnostics are additive"
    );
}

/// S4 proof B for `doctor` — a `completion` slot that declares nothing: the
/// section is the only addition, and it gains no wire-shape line.
#[test]
fn a_completion_provider_adds_only_its_section_to_doctor() {
    let (_dir, config) = seeded_config(NO_WIRE_FIELDS_TOML);

    let output = run(&["doctor"], &config);
    let stdout = stdout_of(&output);

    assert_eq!(
        output.status.code(),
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
    let (dir, config) = seeded_config(NO_WIRE_FIELDS_TOML);

    let stdout = stdout_of(&run(&["doctor"], &config));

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
        redact_nondeterministic(dir.path(), doctor_completion_section(&stdout))
    );
}

/// Two diagnostics, one truth for the completion slot too: the same five
/// selectors, the same values, rendered by the same code.
#[test]
fn doctor_and_show_agree_on_the_completion_wire_shape() {
    let (_dir, config) = seeded_config(WIRE_CONFIGURED_TOML);

    let show = stdout_of(&run(&["show"], &config));
    let doctor = stdout_of(&run(&["doctor"], &config));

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
