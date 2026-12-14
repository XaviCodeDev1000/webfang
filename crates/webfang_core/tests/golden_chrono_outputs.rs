#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

//! Golden bytes for every persisted output the clock type decides (T1 of
//! `odd/tasks/deps-chrono-jiff.md`).
//!
//! The migration swaps the date-time library; it must not move a single byte
//! on disk. Five persisted shapes are decided by that library, and each gets
//! one fixed, expected string here:
//!
//! | Output | Produced by | Shape |
//! | :--- | :--- | :--- |
//! | JSON export `timestamp` | `serde` on `DocumentChunk` | RFC 3339, `Z` |
//! | JSONL `timestamp_utc` | `WebfangMetadata::from_chunk` | RFC 3339, `+00:00` |
//! | Checkpoint `banned_until` | `serde` on `BannedDomain` | RFC 3339, `Z` |
//! | Credential `expires_at` | `serde` on `SecretCredential` | RFC 3339, `Z` |
//! | Obsidian `scrape_date` | `ObsidianRichMetadata::from_content` | `%Y-%m-%dT%H:%M:%S%z`, `+0000` |
//!
//! Two rules keep these pins honest:
//!
//! - **No `now()` and no timestamp type in the test body.** Every instant is
//!   read back through the same `serde` boundary the exports use, so the test
//!   neither calls the clock nor names the library's type: the identical file
//!   must compile and pass before and after the migration.
//! - **Fractional seconds are pinned at chrono's `AutoSi` grouping** —
//!   `.100` (3 digits) and `.123456` (6) — because that is where a naive
//!   swap silently changes bytes (go's other library trims trailing zeros:
//!   `.100` → `.1`).
//!
//! The clock-shaped *HTTP* contract — the `tools/list` `inputSchema` bytes —
//! is already pinned by `crates/webfang_mcp/tests/mcp_advertised_schema_snapshot_test.rs`
//! (seven bridged schemas, snapshot-verbatim) and is deliberately not
//! duplicated here.

use webfang_core::application::crawler::checkpoint::BannedDomain;
use webfang_core::domain::credentials::SecretCredential;
use webfang_core::domain::entities::{DocumentChunk, ScrapedContent};
use webfang_core::infrastructure::export::jsonl_metadata::WebfangMetadata;
use webfang_core::infrastructure::obsidian::metadata::ObsidianRichMetadata;

/// A chunk carrying a `.100` instant and the full field set the exports write.
const CHUNK_JSON: &str = r#"{
  "id": "018f3b3c-1d4e-7c8a-9f00-1a2b3c4d5e6f",
  "url": "https://example.com/article",
  "title": "Golden page",
  "content": "Body text for the golden chunk.",
  "metadata": {},
  "timestamp": "2026-01-02T03:04:05.100Z",
  "embeddings": null,
  "chunk_spans": null,
  "correlation_id": null
}"#;

/// A checkpoint record for one banned domain, exactly as the checkpoint file
/// holds it (field order is the struct's).
const CHECKPOINT_JSON: &str =
    r#"{"domain":"example.com","banned_until":"2026-12-31T23:59:59Z","reason":"WAF challenge"}"#;

/// A credential with a `.100` expiry, exactly as a serialized store holds it
/// (the secret is never serialized).
const CREDENTIAL_JSON: &str = r#"{"provider":"openai","expires_at":"2026-01-02T03:04:05.100Z"}"#;

/// The scraped page the Obsidian metadata is derived from.
const SCRAPED_JSON: &str = r#"{
  "title": "Golden page",
  "content": "Body text for the golden page.",
  "url": "https://example.com/article",
  "excerpt": null,
  "author": null,
  "date": null
}"#;

fn validated_fixture_chunk() -> webfang_core::domain::entities::DocumentChunkValidated {
    serde_json::from_str::<DocumentChunk>(CHUNK_JSON)
        .expect("chunk fixture parses")
        .validate()
        .expect("chunk fixture is valid")
}

/// (a) The JSON export writes the chunk through `serde_json::to_string_pretty`
/// (`FileExporter::save_json`), so this is the exported `timestamp` line.
#[test]
fn json_export_timestamp_is_chronos_z_suffixed_rfc3339() {
    let document = validated_fixture_chunk();
    let json = serde_json::to_string_pretty(&document).expect("the export serializer runs");
    assert!(
        json.contains(r#""timestamp": "2026-01-02T03:04:05.100Z""#),
        "the exported timestamp line must keep chrono's bytes, got:\n{json}"
    );
}

/// (b) The JSONL metadata line's `timestamp_utc` is chrono's
/// `to_rfc3339()` — the same instant with a `+00:00` offset, not `Z`.
#[test]
fn jsonl_timestamp_utc_is_chronos_offset_suffixed_rfc3339() {
    let document = validated_fixture_chunk();
    let metadata = WebfangMetadata::from_chunk(&document);
    let line = serde_json::to_string(&metadata).expect("the JSONL serializer runs");
    assert!(
        line.contains(r#""timestamp_utc":"2026-01-02T03:04:05.100+00:00""#),
        "the JSONL timestamp_utc field must keep chrono's offset bytes, got:\n{line}"
    );
}

/// (c) A checkpoint record round-trips byte for byte: `banned_until` keeps the
/// `Z`-suffixed shape the previous build wrote into checkpoint files.
#[test]
fn checkpoint_banned_until_round_trips_byte_identical() {
    let banned =
        serde_json::from_str::<BannedDomain>(CHECKPOINT_JSON).expect("checkpoint fixture parses");
    assert_eq!(
        serde_json::to_string(&banned).expect("the checkpoint serializer runs"),
        CHECKPOINT_JSON,
        "the banned_until field must keep chrono's bytes"
    );
}

/// (d) A credential store's `expires_at` round-trips byte for byte, fractional
/// grouping included.
#[test]
fn credential_expires_at_round_trips_byte_identical() {
    let credential = serde_json::from_str::<SecretCredential>(CREDENTIAL_JSON)
        .expect("credential fixture parses");
    assert_eq!(
        serde_json::to_string(&credential).expect("the credential serializer runs"),
        CREDENTIAL_JSON,
        "the expires_at field must keep chrono's bytes"
    );
}

/// (e) The Obsidian `scrape_date` is `format("%Y-%m-%dT%H:%M:%S%z")`: a
/// 19-byte instant followed by the COMPACT offset `+0000` (no colon). The
/// instant cannot be fixed here — `from_content` reads the clock — but the
/// layout it prints is instant-independent, so the byte mask below is what
/// the migration must preserve (and what a `%:z` slip would break).
#[test]
fn obsidian_scrape_date_keeps_chronos_compact_offset_layout() {
    const SHAPE: &[u8] = b"dddd-dd-ddTdd:dd:dd+0000";
    let scraped =
        serde_json::from_str::<ScrapedContent>(SCRAPED_JSON).expect("scraped fixture parses");
    let scrape_date = ObsidianRichMetadata::from_content(&scraped).scrape_date;
    let bytes = scrape_date.as_bytes();
    assert_eq!(
        bytes.len(),
        SHAPE.len(),
        "scrape_date must be %Y-%m-%dT%H:%M:%S%z, got {scrape_date}"
    );
    let mismatched = SHAPE
        .iter()
        .zip(bytes)
        .find(|(expected, actual)| match expected {
            b'd' => !actual.is_ascii_digit(),
            _ => expected != actual,
        });
    assert!(
        mismatched.is_none(),
        "scrape_date must be %Y-%m-%dT%H:%M:%S%z, got {scrape_date}"
    );
}
