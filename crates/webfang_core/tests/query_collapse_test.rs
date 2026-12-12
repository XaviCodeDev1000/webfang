#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

//! S1 / S2 / S3 / S4 of #3185 — the dedup query policy is ONE value, the
//! default identity is byte-identical to the pre-slice one, a rejected query
//! duplicate is counted and reported, and a store written under another policy
//! is RE-KEYED so `--resume` finds the pages it already has.
//!
//! The trio at the bottom is the proof this slice exists for: with `keep`
//! armed the writer persists TWO records and the next resumed export drives
//! nothing; with `drop` armed the same two pages collapse to ONE record. A
//! writer that ignored the policy would fail the `keep` half and a reader that
//! ignored it would fail both.

#[path = "common/mod.rs"]
mod common;

use tempfile::TempDir;
use url::Url;
use webfang_core::application::export_factory::{process_results, ResumeContext};
use webfang_core::application::resume::filter_committed;
use webfang_core::application::UrlDeduplicator;
use webfang_core::domain::url_validation::{dedup_key, DedupQueryPolicy};
use webfang_core::domain::{CrawlerConfig, DiscoveredUrl, ScrapedContent, ValidUrl};
use webfang_core::infrastructure::crawler::url_queue::UrlQueue;
use webfang_core::infrastructure::export::{DomainRecords, RawRecord, RecordStore};
use webfang_core::ExportFormat;

use common::trace_capture;

// =========================================================================
// Fixtures
// =========================================================================

const LIST_PAGE_1: &str = "https://example.com/list?page=1";
const LIST_PAGE_2: &str = "https://example.com/list?page=2";
const OTHER_PAGE: &str = "https://example.com/other?x=1";
const LIST_KEY: &str = "https://example.com/list";

fn frontier_url(raw: &str) -> DiscoveredUrl {
    let url = Url::parse(raw).expect("fixture url must parse");
    let parent = Url::parse("https://example.com/").expect("fixture parent must parse");
    DiscoveredUrl::html(url, 0, parent)
}

fn scraped(raw: &str, body: &str) -> ScrapedContent {
    ScrapedContent {
        title: "list".to_string(),
        content: body.to_string(),
        url: ValidUrl::parse(raw).expect("fixture url must be valid"),
        excerpt: None,
        author: None,
        date: None,
        html: None,
        assets: Vec::new(),
        correlation_id: None,
        quality_hint: None,
    }
}

/// The two pages that differ only by their query string.
fn two_pages() -> [ScrapedContent; 2] {
    [
        scraped(LIST_PAGE_1, "page one"),
        scraped(LIST_PAGE_2, "page two"),
    ]
}

fn record(key: &str, url: &str, updated_at: i64) -> RawRecord {
    let mut record = common::committed_record(url);
    record.canonical_url = key.to_string();
    record.updated_at = updated_at;
    record
}

/// A store for these fixtures, armed with `policy`.
fn store_under(dir: &TempDir, policy: DedupQueryPolicy) -> RecordStore {
    RecordStore::new("example.com")
        .with_state_dir(dir.path().to_path_buf())
        .with_dedup_query_policy(policy)
}

fn envelope(dir: &TempDir, domain: &str) -> serde_json::Value {
    let store = RecordStore::new(domain).with_state_dir(dir.path().to_path_buf());
    let bytes = std::fs::read(store.state_path()).expect("state file must exist");
    serde_json::from_slice(&bytes).expect("state file must be JSON")
}

fn recorded_policy(dir: &TempDir) -> Option<String> {
    envelope(dir, "example.com")
        .get("dedup_query_policy")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
}

/// One resumed export of `pages` into `store`; returns the URLs it drove.
fn drive(store: &RecordStore, dir: &TempDir, pages: &[ScrapedContent]) -> Vec<String> {
    let ctx = ResumeContext::for_store(store, store.dedup_query_policy()).with_resume(true);
    process_results(
        pages,
        dir.path().to_path_buf(),
        ExportFormat::Jsonl,
        "export",
        Some(&ctx),
    )
    .expect("the export succeeds")
    .processed_urls
}

/// How many of `urls` the resume gate still considers pending.
fn pending(store: &RecordStore, policy: DedupQueryPolicy, urls: &[&str]) -> usize {
    let parsed = urls
        .iter()
        .map(|u| Url::parse(u).expect("fixture url"))
        .collect::<Vec<_>>();
    filter_committed(parsed, store, policy)
        .expect("the store reads")
        .0
        .len()
}

/// Push both query variants into one frontier under `policy` and return
/// `(queued, rejected query duplicates, seen)`.
fn frontier_report(policy: DedupQueryPolicy) -> (usize, usize, usize) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("current-thread runtime");
    runtime.block_on(async {
        let queue = UrlQueue::with_dedup_query_policy(policy);
        let first = queue.push(frontier_url(LIST_PAGE_1)).await;
        let second = queue.push(frontier_url(LIST_PAGE_2)).await;
        assert!(first, "the first variant always enqueues");
        let queued = queue.len().await;
        assert_eq!(
            queued,
            usize::from(first) + usize::from(second),
            "the fetched set is exactly the accepted pushes"
        );
        (
            queued,
            queue.query_duplicates_rejected(),
            queue.seen_count(),
        )
    })
}

// =========================================================================
// S3 — the default identity is byte-identical to the pre-slice key
// =========================================================================

/// The pre-slice bytes, measured on `main@ca46d96a` BEFORE this slice through
/// the public `normalize_url(strip_www: true, query_policy: All)`: every pair
/// below is what `canonical_key` returned then. If the default shifts, this
/// fails on the exact URL whose bytes moved.
#[test]
fn default_identity_is_byte_identical_to_the_pre_slice_key() {
    assert_eq!(
        DedupQueryPolicy::default(),
        DedupQueryPolicy::Drop,
        "the default identity must stay the pre-slice policy"
    );

    const CASES: [(&str, &str); 12] = [
        (
            "https://WWW.Example.com/a?x=1#frag",
            "https://example.com/a",
        ),
        (LIST_PAGE_1, LIST_KEY),
        ("https://example.com/list?page=2&sort=asc", LIST_KEY),
        ("https://example.com", "https://example.com"),
        ("https://example.com/", "https://example.com"),
        ("https://example.com/index.html", "https://example.com"),
        ("https://example.com/page/", "https://example.com/page/"),
        ("https://example.com/page", "https://example.com/page"),
        (
            "https://example.com/page#section",
            "https://example.com/page",
        ),
        ("not-a-url", "not-a-url"),
        ("https://example.com:443/page", "https://example.com/page"),
        ("javascript:void(0)", "javascript:void(0)"),
    ];
    for (url, pre_slice) in CASES {
        assert_eq!(
            dedup_key(url, DedupQueryPolicy::default()),
            pre_slice,
            "default key for {url}"
        );
        assert_eq!(
            dedup_key(url, DedupQueryPolicy::Drop),
            pre_slice,
            "`drop` key for {url}"
        );
    }

    // The flag's default is the same value, so a flagless run cannot shift it.
    let seed = Url::parse("https://example.com").expect("seed");
    assert_eq!(
        CrawlerConfig::new(seed.clone()).dedup_query_policy,
        DedupQueryPolicy::Drop
    );
    assert_eq!(
        CrawlerConfig::builder(seed).build().dedup_query_policy,
        DedupQueryPolicy::Drop
    );
}

// =========================================================================
// S1 — the frontier counts the rejected query duplicates
// =========================================================================

#[test]
fn frontier_counts_the_query_duplicate_it_rejected() {
    let events = trace_capture::capture(|| {
        let (queued, rejected, seen) = frontier_report(DedupQueryPolicy::Drop);
        // The fetched set is unchanged: one page, one frontier entry.
        assert_eq!(queued, 1);
        assert_eq!(seen, 1);
        assert_eq!(rejected, 1, "one query-bearing duplicate was rejected");
    });

    let event = events
        .iter()
        .find(|event| event.field("survivor") == Some(LIST_KEY))
        .expect("the collapse must be a structured event");
    assert_eq!(event.field("dropped"), Some(LIST_PAGE_2));
    assert_eq!(event.field("rejected_query_duplicates"), Some("1"));
    assert_eq!(event.field("dedup_query_policy"), Some("drop"));
}

/// The counter is a VOLUME metric, not a page count: the same query URL seen
/// twice is one page that was fetched zero extra times, and the second push is
/// still a rejection the operator can see in the summary.
#[test]
fn repeated_query_url_counts_once_per_rejection() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("current-thread runtime");
    let (queued, rejected) = runtime.block_on(async {
        let queue = UrlQueue::with_dedup_query_policy(DedupQueryPolicy::Drop);
        assert!(queue.push(frontier_url(LIST_PAGE_2)).await);
        assert!(!queue.push(frontier_url(LIST_PAGE_2)).await);
        assert!(!queue.push(frontier_url(LIST_PAGE_2)).await);
        (queue.len().await, queue.query_duplicates_rejected())
    });
    assert_eq!(queued, 1, "one document, one frontier entry");
    assert_eq!(rejected, 2, "two rejections, never a page count");
}

#[test]
fn keep_policy_keeps_query_variants_distinct_in_frontier_and_visited_set() {
    let (queued, rejected, _) = frontier_report(DedupQueryPolicy::Keep);
    assert_eq!(queued, 2, "`keep` is two pages, not one");
    assert_eq!(rejected, 0);

    let dedup = UrlDeduplicator::with_dedup_query_policy(DedupQueryPolicy::Keep);
    assert!(dedup.try_insert(LIST_PAGE_1));
    assert!(dedup.try_insert(LIST_PAGE_2));
    assert_eq!(dedup.len(), 2);

    let default_dedup = UrlDeduplicator::with_dedup_query_policy(DedupQueryPolicy::Drop);
    assert!(default_dedup.try_insert(LIST_PAGE_1));
    assert!(!default_dedup.try_insert(LIST_PAGE_2));
    assert_eq!(default_dedup.len(), 1);
}

// =========================================================================
// S2 — the identity is ONE value, and the type makes a stray literal
//      unrepresentable
// =========================================================================

/// `NormalizeConfig` has private fields: the only constructions an external
/// caller can name are intent-level, and each derives its query handling from
/// the policy. A caller therefore cannot hard-code `RemoveQueryParameters::All`
/// and decide the identity on its own — the compiler, not a grep over three
/// files, is the guard.
#[test]
fn normalize_config_can_only_be_built_from_the_identity() {
    use webfang_core::domain::url_validation::{normalize_url, NormalizeConfig};

    let stripped = NormalizeConfig::dedup(DedupQueryPolicy::Drop);
    let keeping = NormalizeConfig::dedup(DedupQueryPolicy::Keep);
    assert_eq!(
        normalize_url("https://example.com/list?page=2", &stripped),
        LIST_KEY
    );
    assert_eq!(
        normalize_url("https://example.com/list?page=2", &keeping),
        LIST_PAGE_2
    );
    // preserving_query is a normalization intent only: it keeps the query in
    // the normalized string. No production fetch path routes through it —
    // the frontier dedups on NormalizeConfig::dedup(policy) and fetches the
    // surviving discovered URL as-is, so under the default Drop policy
    // paginated variants still collapse to one fetched page.
    assert_eq!(
        normalize_url(
            "https://example.com/list?page=2",
            &NormalizeConfig::preserving_query()
        ),
        LIST_PAGE_2
    );
}

// =========================================================================
// S4 — a store written under another policy is re-keyed, never silently
//      re-driven
// =========================================================================

#[test]
fn resumed_store_written_under_another_policy_is_rekeyed_not_re_driven() {
    let dir = TempDir::new().expect("tempdir");

    // A store written BEFORE the switch: `drop` keys, one record per page.
    let old = store_under(&dir, DedupQueryPolicy::Drop);
    let mut records = DomainRecords::new();
    for url in [LIST_PAGE_1, OTHER_PAGE] {
        let key = dedup_key(url, DedupQueryPolicy::Drop);
        records.insert(key.clone(), record(&key, url, 1));
    }
    old.save(&records).expect("seed the pre-switch store");
    assert_eq!(recorded_policy(&dir).as_deref(), Some("drop"));

    // The same directory, now under `keep`: the stored keys cannot match, so
    // the load RE-KEYS them under the identity this run computes.
    let switched = store_under(&dir, DedupQueryPolicy::Keep);
    let events = trace_capture::capture(|| {
        let loaded = switched.load().expect("the old store still reads");
        assert_eq!(
            loaded.len(),
            2,
            "the records are preserved, never discarded"
        );
        assert!(
            loaded.contains_key(LIST_PAGE_1),
            "the record is now keyed by the identity this run looks up"
        );
    });
    let event = events
        .iter()
        .find(|event| event.field("active_dedup_query_policy").is_some())
        .expect("the policy change must be reported before anything drives");
    assert_eq!(event.field("stored_dedup_query_policy"), Some("drop"));
    assert_eq!(event.field("active_dedup_query_policy"), Some("keep"));
    assert_eq!(
        event.field("rekeyed_records"),
        Some("2"),
        "both stored keys were produced by the old policy"
    );
    assert!(
        event
            .field("path")
            .is_some_and(|path| path.ends_with("example.com.json")),
        "the event names the state file"
    );
    assert!(
        event.message.contains("drop") && event.message.contains("keep"),
        "the message names both policies: {}",
        event.message
    );

    // S4's promise, and this slice's acceptance criterion: the resumed run
    // does NOT re-drive the pages it already had.
    assert_eq!(
        pending(
            &switched,
            DedupQueryPolicy::Keep,
            &[LIST_PAGE_1, OTHER_PAGE]
        ),
        0,
        "a re-keyed record matches, so the page is skipped"
    );

    // One report per store instance: the alignment is recomputed on every load
    // until a write persists it, and a run with N loads must not log N times.
    let quiet = trace_capture::capture(|| {
        switched.load().expect("the re-keyed store still reads");
    });
    assert!(
        quiet
            .iter()
            .all(|event| event.field("active_dedup_query_policy").is_none()),
        "the same store instance reports the alignment once"
    );

    // A NEW run over the still-unwritten file is still told, because the bytes
    // on disk are still `drop`: honesty lasts until the alignment is persisted.
    let another_run = store_under(&dir, DedupQueryPolicy::Keep);
    let still_old = trace_capture::capture(|| {
        another_run.load().expect("the old store still reads");
    });
    assert!(
        still_old
            .iter()
            .any(|event| event.field("stored_dedup_query_policy") == Some("drop")),
        "every run reports the on-disk identity until a write migrates it"
    );

    // The first write persists both the aligned keys and the active policy.
    another_run
        .update(&mut |_| Ok(()))
        .expect("persist the alignment");
    assert_eq!(recorded_policy(&dir).as_deref(), Some("keep"));
    let after = store_under(&dir, DedupQueryPolicy::Keep);
    let migrated = trace_capture::capture(|| {
        let loaded = after.load().expect("the migrated store reads");
        assert_eq!(loaded.len(), 2);
        assert!(loaded.contains_key(LIST_PAGE_1));
    });
    assert!(
        migrated
            .iter()
            .all(|event| event.field("active_dedup_query_policy").is_none()),
        "a store under the same policy reports nothing"
    );
}

/// The one lossy direction: `keep` -> `drop` makes two variants one document,
/// so one record must win. Deterministic (newest `updated_at`), reported, and
/// never silent.
#[test]
fn switching_keep_to_drop_merges_the_variants_and_says_so() {
    let dir = TempDir::new().expect("tempdir");
    let old = store_under(&dir, DedupQueryPolicy::Keep);
    let mut records = DomainRecords::new();
    records.insert(
        LIST_PAGE_1.to_string(),
        record(LIST_PAGE_1, LIST_PAGE_1, 10),
    );
    records.insert(
        LIST_PAGE_2.to_string(),
        record(LIST_PAGE_2, LIST_PAGE_2, 20),
    );
    old.save(&records).expect("seed the keep store");
    assert_eq!(recorded_policy(&dir).as_deref(), Some("keep"));

    let switched = store_under(&dir, DedupQueryPolicy::Drop);
    let events = trace_capture::capture(|| {
        let loaded = switched.load().expect("the store still reads");
        assert_eq!(loaded.len(), 1, "one document under `drop`");
        assert_eq!(
            loaded.keys().next().map(String::as_str),
            Some(LIST_KEY),
            "the surviving key is the identity's"
        );
    });
    let event = events
        .iter()
        .find(|event| event.field("merged_records") == Some("1"))
        .expect("a merge is data the identity cannot represent; it must be reported");
    assert_eq!(event.field("rekeyed_records"), Some("2"));
    assert!(
        event.message.contains("drop") && event.message.contains("keep"),
        "the message names both policies: {}",
        event.message
    );
    assert!(
        event.message.contains('1'),
        "the message names the count: {}",
        event.message
    );
}

// =========================================================================
// A2 — the writer and the reader agree on the ONE policy value
// =========================================================================

#[test]
fn writer_and_reader_agree_under_keep() {
    let dir = TempDir::new().expect("tempdir");
    let store = store_under(&dir, DedupQueryPolicy::Keep);
    let pages = two_pages();

    assert_eq!(
        drive(&store, &dir, &pages).len(),
        2,
        "both pages are driven"
    );

    let records = store.load().expect("the store reads back");
    assert_eq!(
        records.len(),
        2,
        "`keep` persists TWO records, neither overwriting the other"
    );
    assert!(records.contains_key(LIST_PAGE_1));
    assert!(records.contains_key(LIST_PAGE_2));
    assert_eq!(
        recorded_policy(&dir).as_deref(),
        Some("keep"),
        "the envelope records the policy that produced those keys"
    );

    // The immediately following resume must commit both, not re-drive them.
    assert!(
        drive(&store, &dir, &pages).is_empty(),
        "both URLs are already committed under `keep`"
    );
    assert_eq!(
        pending(&store, DedupQueryPolicy::Keep, &[LIST_PAGE_1, LIST_PAGE_2]),
        0,
        "the resume gate finds both records"
    );
}

#[test]
fn writer_collapses_the_variants_under_drop() {
    let dir = TempDir::new().expect("tempdir");
    let store = store_under(&dir, DedupQueryPolicy::Drop);

    drive(&store, &dir, &two_pages());

    let records = store.load().expect("the store reads back");
    assert_eq!(
        records.len(),
        1,
        "`drop` collapses the two variants into one record"
    );
    assert_eq!(records.keys().next().map(String::as_str), Some(LIST_KEY));
    assert_eq!(
        recorded_policy(&dir).as_deref(),
        Some("drop"),
        "the default run records `drop`"
    );

    // The frontier counts the same collapse it always performed (S1).
    let (queued, rejected, _) = frontier_report(DedupQueryPolicy::Drop);
    assert_eq!(queued, 1);
    assert_eq!(rejected, 1);

    // A resumed `drop` run drives nothing: one key already covers both.
    assert_eq!(
        pending(&store, DedupQueryPolicy::Drop, &[LIST_PAGE_1, LIST_PAGE_2]),
        0,
        "both variants collapse onto one record"
    );
}

#[test]
fn dedup_query_policy_parses_its_two_labels() {
    assert_eq!(
        "drop".parse::<DedupQueryPolicy>(),
        Ok(DedupQueryPolicy::Drop)
    );
    assert_eq!(
        "keep".parse::<DedupQueryPolicy>(),
        Ok(DedupQueryPolicy::Keep)
    );
    assert!("KEEP".parse::<DedupQueryPolicy>().is_err());
    assert!("banana".parse::<DedupQueryPolicy>().is_err());
    assert_eq!(DedupQueryPolicy::Drop.as_str(), "drop");
    assert_eq!(DedupQueryPolicy::Keep.as_str(), "keep");
}
