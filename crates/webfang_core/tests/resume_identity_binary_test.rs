#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

//! T5/S3 (#3297) — the record-store identity condition, driven by the REAL
//! binary over a REAL `--state-dir` checkpoint.
//!
//! `query_collapse_test.rs` proves the same invariant in-process: a
//! `RecordStore` handed to `process_results`. The shape missing there is the one
//! an operator actually runs — a checkpoint THIS build wrote, a stored key of
//! foreign identity sitting inside it, and a second process that must not fetch
//! a page it already has. Ground truth is the mock server's request log: the
//! export result cannot answer "was this fetched" for a page that later fails
//! the content guard and produces no line.
//!
//! Rows:
//! 1. the default identity resumes the checkpoint it wrote, byte for byte;
//! 2. a stored key of foreign identity is resolved, not re-driven;
//! 3. a policy mismatch cannot silently re-drive, and the run that writes
//!    resolves the stale aliases on disk;
//! 4. control for row 2 — with a checkpoint that DECLARES the identity the run
//!    uses, the same foreign key is not found, so row 2's zero hits come from
//!    the alignment and not from the fixture.
//!
//! No expected key or policy label is spelled out as a literal: every
//! expectation is derived from `DedupQueryPolicy::default()` / `::Keep` or read
//! back from the checkpoint the binary itself wrote, so a shifted identity fails
//! loudly instead of matching a literal that rots.

#[path = "common/mod.rs"]
mod common;

use std::io::BufRead as _;
use std::path::Path;

use common::cli_harness::{mock_sitemap, BehavioralTest};
use tempfile::TempDir;
use webfang_core::domain::page_state::PageStatus;
use webfang_core::domain::url_validation::{dedup_key, DedupQueryPolicy};
use webfang_core::infrastructure::export::{DomainRecords, RawRecord, RecordStore};
use wiremock::matchers::{method, path as wm_path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Host the state file is keyed by (`domain_from_url` drops the port), so every
/// wiremock run collides on `127.0.0.1.json`; one temp dir per test keeps that
/// collision from becoming contamination.
const DOMAIN: &str = "127.0.0.1";

// ---------------------------------------------------------------------------
// Fixture
// ---------------------------------------------------------------------------

/// The site every row resumes against.
struct Site {
    /// Served for `/list`, whatever the query string says.
    list: String,
    /// A plain page, committed by the first run in every row.
    fresh: String,
    /// `list?page=1` + `fresh` — what the first run discovers.
    first: String,
    /// `first` + `second` — what a resumed run discovers.
    later: String,
    /// Both paginated variants + `fresh` — the collapse under test.
    collapsed: String,
}

impl Site {
    /// `list?page=1` — the variant the first run always discovers.
    fn list_page(&self) -> String {
        format!("{}?page=1", self.list)
    }
}

fn page_body(label: &str) -> String {
    format!(
        "<html><body><article><h1>{label}</h1><p>The body of {label} carries enough \
         substantive text to pass the minimum-content guard comfortably.</p></article></body></html>"
    )
}

/// Mount one page and return its absolute URL.
async fn mount_page(server: &MockServer, route: &str, label: &str) -> String {
    Mock::given(method("GET"))
        .and(wm_path(route))
        .respond_with(ResponseTemplate::new(200).set_body_string(page_body(label)))
        .mount(server)
        .await;
    format!("{}{route}", server.uri())
}

/// Mount a sitemap named `<name>.xml` listing exactly `locs`; returns its URL.
async fn mount_sitemap(server: &MockServer, name: &str, locs: &[&str]) -> String {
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

async fn mount_site(server: &MockServer) -> Site {
    let list = mount_page(server, "/list", "List").await;
    let fresh = mount_page(server, "/fresh", "Fresh").await;
    let second = mount_page(server, "/second", "Second").await;
    let list_page = format!("{list}?page=1");
    let first = mount_sitemap(server, "first", &[&list_page, &fresh]).await;
    let later = mount_sitemap(server, "later", &[&list_page, &fresh, &second]).await;
    let other_page = format!("{list}?page=2");
    let collapsed = mount_sitemap(server, "collapsed", &[&list_page, &other_page, &fresh]).await;
    Site {
        list,
        fresh,
        first,
        later,
        collapsed,
    }
}

/// Requests the mock server received for one path, with or without a query —
/// the only surface that can answer "was this page fetched again".
async fn hits(server: &MockServer, route: &str) -> usize {
    server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|request| request.url.path() == route)
        .count()
}

// ---------------------------------------------------------------------------
// Harness
// ---------------------------------------------------------------------------

fn store_under(dir: &Path, policy: DedupQueryPolicy) -> RecordStore {
    RecordStore::new(DOMAIN)
        .with_state_dir(dir.to_path_buf())
        .with_dedup_query_policy(policy)
}

/// The checkpoint as the production reader sees it: loaded through a store
/// armed with `policy`, so the same alignment the binary performs applies.
fn checkpoint(dir: &Path, policy: DedupQueryPolicy) -> DomainRecords {
    store_under(dir, policy)
        .load()
        .expect("the checkpoint the binary wrote must read back")
}

/// The policy label the ENVELOPE declares, read from the bytes rather than
/// through a store: this is what proves the run recorded the identity it applied.
fn declared_policy(dir: &Path) -> String {
    let path = store_under(dir, DedupQueryPolicy::default()).state_path();
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()));
    let envelope: serde_json::Value = serde_json::from_slice(&bytes).expect("state file is JSON");
    envelope
        .get("dedup_query_policy")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("envelope at {} carries no policy label", path.display()))
        .to_string()
}

/// The record a checkpoint under `policy` must hold for `url`.
fn record_at(records: &DomainRecords, url: &str, policy: DedupQueryPolicy) -> RawRecord {
    let key = dedup_key(url, policy);
    records.get(&key).cloned().unwrap_or_else(|| {
        panic!(
            "no record for {url} under {policy} (expected key {key}); keys on disk: {:?}",
            records.keys().collect::<Vec<_>>()
        )
    })
}

/// The serialized records of `urls`, keyed by their identity — the value a
/// "byte-identical" claim compares across runs.
fn serialized(
    records: &DomainRecords,
    urls: &[&str],
    policy: DedupQueryPolicy,
) -> serde_json::Value {
    let mut out = serde_json::Map::new();
    for url in urls {
        let key = dedup_key(url, policy);
        let record = record_at(records, url, policy);
        out.insert(
            key,
            serde_json::to_value(&record).expect("a record always serializes"),
        );
    }
    serde_json::Value::Object(out)
}

/// Write a checkpoint of `source`'s records under `keys`, and declare `keys`'
/// identity as `declared` in the envelope.
///
/// The two are separate on purpose: a truthful checkpoint has them equal (row
/// 2), a checkpoint that cannot be repaired has them disagree (row 4).
fn seed(
    state_dir: &Path,
    source: &DomainRecords,
    urls: &[&str],
    keys: DedupQueryPolicy,
    declared: DedupQueryPolicy,
) -> DomainRecords {
    let mut seeded = DomainRecords::new();
    for url in urls {
        let key = dedup_key(url, keys);
        let mut record = record_at(source, url, DedupQueryPolicy::default());
        record.url = (*url).to_string();
        record.canonical_url = key.clone();
        seeded.insert(key, record);
    }
    store_under(state_dir, declared)
        .save(&seeded)
        .expect("seed the foreign-identity checkpoint");
    seeded
}

/// The keys of `urls` that the two identities DISAGREE about — the only ones an
/// alignment can move. A URL without a query keeps its identity either way.
fn moved_keys(urls: &[&str], from: DedupQueryPolicy, to: DedupQueryPolicy) -> Vec<String> {
    urls.iter()
        .map(|url| (dedup_key(url, from), dedup_key(url, to)))
        .filter(|(from_key, to_key)| from_key != to_key)
        .map(|(from_key, _)| from_key)
        .collect()
}

/// One `--resume` sitemap run of the real binary against `state_dir`.
///
/// `--no-checkpoint` keeps the engine's crawl frontier out of the measurement:
/// a checkpoint that already visited a URL would skip it at the frontier, and
/// that silence would be mistaken for the record store doing its job. The
/// subject here is the record store (same reason `transactional_store_test.rs`
/// passes it).
fn resume_cmd(
    t: &BehavioralTest,
    state_dir: &Path,
    sitemap: &str,
    trace: Option<&Path>,
) -> assert_cmd::Command {
    let mut cmd = t.state_dir_cmd(state_dir);
    cmd.arg("--use-sitemap")
        .arg("--sitemap-url")
        .arg(sitemap)
        .arg("--no-checkpoint")
        .arg("--delay-ms")
        .arg("0")
        .arg("--quiet");
    if let Some(trace) = trace {
        cmd.arg("--trace-file").arg(trace);
    }
    cmd
}

fn run(mut cmd: assert_cmd::Command, what: &str) {
    let output = cmd.output().expect("spawn the webfang binary");
    assert!(
        output.status.success(),
        "{what} must succeed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Every identity-alignment report in the trace JSONL. The report is emitted
/// once per store instance, and one run builds more than one (the gate's view
/// and the writer's), so the contract is "at least one, never contradicting".
fn alignment_events(trace: &Path) -> Vec<serde_json::Value> {
    let file = std::fs::File::open(trace)
        .unwrap_or_else(|e| panic!("the trace file at {} must exist: {e}", trace.display()));
    std::io::BufReader::new(file)
        .lines()
        .map(|line| line.expect("read a trace line"))
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str::<serde_json::Value>(&line).expect("valid trace JSON"))
        .filter(|event| event["fields"]["active_dedup_query_policy"].is_string())
        .collect()
}

/// The integer field `name` of a trace event, whether the layer kept it as a
/// number or rendered it as text.
fn count_field(event: &serde_json::Value, name: &str) -> u64 {
    let field = &event["fields"][name];
    field
        .as_u64()
        .or_else(|| field.as_str().and_then(|text| text.parse().ok()))
        .unwrap_or_else(|| panic!("`{name}` is not an integer in {event}"))
}

/// Assert that every report describes the same alignment.
fn assert_alignment(
    trace: &Path,
    stored: DedupQueryPolicy,
    active: DedupQueryPolicy,
    rekeyed: usize,
    merged: usize,
) {
    let events = alignment_events(trace);
    assert!(
        !events.is_empty(),
        "a stored key of foreign identity must be reported, never absorbed: {events:?}"
    );
    for event in &events {
        assert_eq!(
            event["fields"]["stored_dedup_query_policy"],
            stored.as_str(),
            "each report names the policy it found: {event}"
        );
        assert_eq!(
            event["fields"]["active_dedup_query_policy"],
            active.as_str(),
            "each report names the policy in force: {event}"
        );
        assert_eq!(
            count_field(event, "rekeyed_records"),
            rekeyed as u64,
            "every moved record is re-keyed exactly once: {event}"
        );
        assert_eq!(
            count_field(event, "merged_records"),
            merged as u64,
            "collisions only happen where the active identity loses information: {event}"
        );
    }
}

// ---------------------------------------------------------------------------
// 1. The default identity resumes the checkpoint it wrote (S1/S3)
// ---------------------------------------------------------------------------

/// A checkpoint written under the shipped default is resumed with the SAME
/// records and no re-fetch: the default identity is untouched, byte for byte,
/// and nothing is re-keyed — which is what "`drop` stays the default" means
/// outside the unit test that pins the key function.
#[tokio::test]
async fn the_default_identity_resumes_the_checkpoint_it_wrote() {
    let t = BehavioralTest::new().await;
    let site = mount_site(&t.server).await;
    let state_dir = TempDir::new().expect("state dir");
    let trace_dir = TempDir::new().expect("trace dir");
    let trace = trace_dir.path().join("resume.jsonl");
    let default = DedupQueryPolicy::default();
    let list_page = site.list_page();

    run(
        resume_cmd(&t, state_dir.path(), &site.first, None),
        "the first run",
    );
    let after_run1 = checkpoint(state_dir.path(), default);
    assert_eq!(
        declared_policy(state_dir.path()),
        default.as_str(),
        "a run with no identity flag records the default identity"
    );
    let before = (
        hits(&t.server, "/list").await,
        hits(&t.server, "/fresh").await,
    );

    run(
        resume_cmd(&t, state_dir.path(), &site.later, Some(&trace)),
        "the resumed run",
    );

    assert_eq!(
        (
            hits(&t.server, "/list").await,
            hits(&t.server, "/fresh").await
        ),
        before,
        "a COMMITTED page must not be re-driven under the default identity"
    );
    assert_eq!(
        hits(&t.server, "/second").await,
        1,
        "the page the checkpoint does not hold is driven exactly once"
    );

    let pages = [list_page.as_str(), site.fresh.as_str()];
    let after_run2 = checkpoint(state_dir.path(), default);
    assert_eq!(
        serialized(&after_run2, &pages, default),
        serialized(&after_run1, &pages, default),
        "the resume run must leave the already-committed records byte-identical"
    );
    assert!(
        alignment_events(&trace).is_empty(),
        "the default identity finds the keys it wrote: nothing may be re-keyed"
    );
}

// ---------------------------------------------------------------------------
// 2. A foreign identity key is resolved, not re-driven (S3)
// ---------------------------------------------------------------------------

/// The same documents recorded under the identity of the OTHER policy are
/// re-keyed from each record's own `url` when the store loads, so the resume
/// gate finds them instead of fetching them again. The report is in the trace,
/// never silent, and the write persists the resolved keys.
#[tokio::test]
async fn a_foreign_identity_key_is_resolved_instead_of_re_driven() {
    let t = BehavioralTest::new().await;
    let site = mount_site(&t.server).await;
    let state_dir = TempDir::new().expect("state dir");
    let trace_dir = TempDir::new().expect("trace dir");
    let trace = trace_dir.path().join("resolved.jsonl");
    let default = DedupQueryPolicy::default();
    let keep = DedupQueryPolicy::Keep;

    run(
        resume_cmd(&t, state_dir.path(), &site.later, None),
        "the first run",
    );
    let after_run1 = checkpoint(state_dir.path(), default);
    let before = (
        hits(&t.server, "/list").await,
        hits(&t.server, "/fresh").await,
    );

    // An older run under a query-KEEPING identity recorded the same documents
    // under keys this build's `drop` identity can never look up. The records
    // themselves come from run 1, so only their identity is foreign.
    let list_page = site.list_page();
    let pages = [list_page.as_str(), site.fresh.as_str()];
    let foreign = seed(state_dir.path(), &after_run1, &pages, keep, keep);
    assert_eq!(
        declared_policy(state_dir.path()),
        keep.as_str(),
        "the seeded checkpoint declares the identity that produced its keys"
    );
    let stale = moved_keys(&pages, keep, default);

    run(
        resume_cmd(&t, state_dir.path(), &site.later, Some(&trace)),
        "the resolving resume run",
    );

    assert_eq!(
        (
            hits(&t.server, "/list").await,
            hits(&t.server, "/fresh").await
        ),
        before,
        "the foreign keys name COMMITTED pages: resolving them must NOT re-drive them"
    );
    assert_alignment(&trace, keep, default, stale.len(), 0);
    assert!(
        !stale.is_empty(),
        "the fixture must actually hold a key the active identity cannot compute"
    );

    // The run that wrote resolved the aliases on disk: the checkpoint now
    // declares the active identity and holds no key of the old one.
    assert_eq!(
        declared_policy(state_dir.path()),
        default.as_str(),
        "the write persists the identity that produced the keys it saved"
    );
    let resolved = checkpoint(state_dir.path(), default);
    for key in foreign.keys().filter(|key| stale.contains(*key)) {
        assert!(
            !resolved.contains_key(key),
            "the stale alias {key} must not survive the write: {:?}",
            resolved.keys().collect::<Vec<_>>()
        );
    }
    for url in pages {
        assert_eq!(
            record_at(&resolved, url, default).status,
            PageStatus::Committed,
            "the document keeps its committed lifecycle position under the active identity"
        );
    }
}

// ---------------------------------------------------------------------------
// 3. A policy mismatch cannot silently re-drive pages (S1/S3)
// ---------------------------------------------------------------------------

/// Two paginated variants that the active identity collapses into ONE document
/// are neither re-driven nor left behind: the run that writes resolves both
/// aliases on disk, keeps the deterministic survivor, and reports the merge.
#[tokio::test]
async fn a_policy_mismatch_cannot_silently_re_drive_pages() {
    let t = BehavioralTest::new().await;
    let site = mount_site(&t.server).await;
    let state_dir = TempDir::new().expect("state dir");
    let trace_dir = TempDir::new().expect("trace dir");
    let trace = trace_dir.path().join("collapsed.jsonl");
    let default = DedupQueryPolicy::default();
    let keep = DedupQueryPolicy::Keep;
    let list_key = dedup_key(&site.list_page(), default);

    run(
        resume_cmd(&t, state_dir.path(), &site.collapsed, None),
        "the first run",
    );
    let after_run1 = checkpoint(state_dir.path(), default);
    let before = (
        hits(&t.server, "/list").await,
        hits(&t.server, "/fresh").await,
    );

    // The older query-keeping run recorded BOTH variants; `fresh` is missing on
    // purpose, so this run has work and therefore writes what it resolved.
    let mut older = DomainRecords::new();
    for (variant, updated_at) in [("?page=1", 10_i64), ("?page=2", 20_i64)] {
        let url = format!("{list_key}{variant}");
        let key = dedup_key(&url, keep);
        let mut record = record_at(&after_run1, &site.list_page(), default);
        record.url = url;
        record.canonical_url = key.clone();
        record.updated_at = updated_at;
        older.insert(key, record);
    }
    store_under(state_dir.path(), keep)
        .save(&older)
        .expect("seed the query-keeping checkpoint");

    run(
        resume_cmd(&t, state_dir.path(), &site.collapsed, Some(&trace)),
        "the collapsing resume run",
    );

    assert_eq!(
        hits(&t.server, "/list").await,
        before.0,
        "both variants are the same COMMITTED document: neither may be re-driven"
    );
    assert_eq!(
        hits(&t.server, "/fresh").await,
        before.1 + 1,
        "the page missing from the checkpoint must be driven exactly once more"
    );
    assert_alignment(&trace, keep, default, older.len(), 1);

    let resolved = checkpoint(state_dir.path(), default);
    assert_eq!(
        declared_policy(state_dir.path()),
        default.as_str(),
        "the run that writes records the identity it applied"
    );
    assert!(
        resolved.keys().all(|key| !key.contains("?page=")),
        "the run that writes must resolve the stale aliases on disk: {:?}",
        resolved.keys().collect::<Vec<_>>()
    );
    let survivor = resolved
        .get(&list_key)
        .unwrap_or_else(|| panic!("the document must be stored as {list_key}"));
    assert_eq!(
        survivor.status,
        PageStatus::Committed,
        "the surviving record keeps the committed lifecycle position"
    );
    assert_eq!(
        survivor.url,
        format!("{list_key}?page=2"),
        "the record with the newer `updated_at` wins the merge, deterministically"
    );
}

// ---------------------------------------------------------------------------
// 4. Control: the envelope's honesty is what the resolution rests on
// ---------------------------------------------------------------------------

/// The falsifier for row 2. Same fixture, same foreign keys — the ONE difference
/// is that the checkpoint DECLARES the identity this run uses. The alignment is
/// keyed on "the declared policy differs", so it cannot fire, the gate computes
/// keys the checkpoint does not hold, and the document IS fetched again (and its
/// stale aliases survive the run).
///
/// That is the boundary of the S3 condition, kept where it can be seen: the
/// mechanism rests on the envelope recording the policy that produced its keys,
/// which the writer guarantees (a pre-slice file has no field and means `drop`,
/// the only rule that ever wrote one). This row also proves row 2 is not
/// vacuous — a fixture that re-drove nothing for unrelated reasons would fail
/// here.
#[tokio::test]
async fn a_checkpoint_that_misdeclares_its_policy_is_the_one_case_not_resolved() {
    let t = BehavioralTest::new().await;
    let site = mount_site(&t.server).await;
    let state_dir = TempDir::new().expect("state dir");
    let trace_dir = TempDir::new().expect("trace dir");
    let trace = trace_dir.path().join("misdeclared.jsonl");
    let default = DedupQueryPolicy::default();

    run(
        resume_cmd(&t, state_dir.path(), &site.later, None),
        "the first run",
    );
    let after_run1 = checkpoint(state_dir.path(), default);
    let before = hits(&t.server, "/list").await;
    // Foreign keys, but the envelope claims the DEFAULT policy: no read can tell
    // which rule produced these bytes.
    let list_page = site.list_page();
    let pages = [list_page.as_str(), site.fresh.as_str()];
    seed(
        state_dir.path(),
        &after_run1,
        &pages,
        DedupQueryPolicy::Keep,
        default,
    );

    run(
        resume_cmd(&t, state_dir.path(), &site.later, Some(&trace)),
        "the misdeclared resume run",
    );

    assert!(
        hits(&t.server, "/list").await > before,
        "an unresolvable foreign key re-drives the document — this is what row 2 avoids"
    );
    assert!(
        alignment_events(&trace).is_empty(),
        "a checkpoint that declares the active policy triggers no alignment: {:?}",
        alignment_events(&trace)
    );
}

// ---------------------------------------------------------------------------
// 5. The reverse direction: a Drop checkpoint resumed under Keep (#3390)
// ---------------------------------------------------------------------------

/// The mirror of row 2, and the direction an operator hits when opting
/// INTO query-keeping on an existing checkpoint: records the shipped
/// default (`drop`) wrote are re-keyed from each record's own `url` when
/// a `keep` run loads them, so the resume gate finds them instead of
/// fetching them again. Expectations are derived from the policy values
/// (`moved_keys`), never from literals.
#[tokio::test]
async fn a_drop_checkpoint_resolved_under_keep_is_not_re_driven() {
    let t = BehavioralTest::new().await;
    let site = mount_site(&t.server).await;
    let state_dir = TempDir::new().expect("state dir");
    let trace_dir = TempDir::new().expect("trace dir");
    let trace = trace_dir.path().join("drop_to_keep.jsonl");
    let default = DedupQueryPolicy::default();
    let keep = DedupQueryPolicy::Keep;

    run(
        resume_cmd(&t, state_dir.path(), &site.later, None),
        "the first run",
    );
    let after_run1 = checkpoint(state_dir.path(), default);
    let before = (
        hits(&t.server, "/list").await,
        hits(&t.server, "/fresh").await,
    );

    // Re-seed the same records under the identity that wrote them (drop),
    // declared truthfully: the precondition is an ordinary default-run
    // checkpoint, exactly what an operator opting into keep already has.
    let list_page = site.list_page();
    let pages = [list_page.as_str(), site.fresh.as_str()];
    let seeded = seed(state_dir.path(), &after_run1, &pages, default, default);
    assert_eq!(
        declared_policy(state_dir.path()),
        default.as_str(),
        "the seeded checkpoint declares the identity that produced its keys"
    );
    let stale = moved_keys(&pages, default, keep);
    assert!(
        !stale.is_empty(),
        "the fixture must hold a key the keep identity computes differently"
    );

    let mut cmd = resume_cmd(&t, state_dir.path(), &site.later, Some(&trace));
    cmd.arg("--dedup-query-policy").arg(keep.as_str());
    run(cmd, "the keep resume run");

    assert_eq!(
        (
            hits(&t.server, "/list").await,
            hits(&t.server, "/fresh").await
        ),
        before,
        "the drop keys name COMMITTED pages: resolving them must NOT re-drive them"
    );
    assert_alignment(&trace, default, keep, stale.len(), 0);

    // The run that wrote resolved the aliases on disk: the checkpoint now
    // declares keep and holds no key of the identity it replaced.
    assert_eq!(
        declared_policy(state_dir.path()),
        keep.as_str(),
        "the write persists the identity that produced the keys it saved"
    );
    let resolved = checkpoint(state_dir.path(), keep);
    for key in seeded.keys().filter(|key| stale.contains(*key)) {
        assert!(
            !resolved.contains_key(key),
            "the stale alias {key} must not survive the write: {:?}",
            resolved.keys().collect::<Vec<_>>()
        );
    }
    for url in pages {
        assert_eq!(
            record_at(&resolved, url, keep).status,
            PageStatus::Committed,
            "the document keeps its committed lifecycle position under the active identity"
        );
    }
}
