//! The single resume gate shared by the scrape and batch paths (D5, PR3).
//!
//! Every `--resume` skip decision flows through [`filter_committed`]: a URL
//! is skipped ONLY when its persisted record reconciles into
//! `Stateful<_, Committed>` through the typed boundary — the type-level gate
//! demanded by SC2. Any other status (or no record at all) re-drives from its
//! recorded position.
//!
//! Fresh-run semantics (A2/E10): every run — with or without `--resume` —
//! issues a fresh [`RunId`] and opens the store WITHOUT discarding prior
//! records. A run without `--resume` simply never consults the skip branch;
//! old records stay on disk and remain queryable.
//!
//! # The identity condition holds (S3, #3297)
//!
//! A key stored by an older run is resolved, never silently re-driven. The store
//! re-keys every record it loads from that record's own `url` under the ACTIVE
//! policy before this gate sees it — `record_store_alignment::align_records`,
//! called from `RecordStore::load_under_lock` — and folds colliding variants
//! into one record (newer `updated_at` wins) while reporting the counts. So this
//! gate keeps computing exactly ONE key per URL under the run's identity, and
//! the stored keys have already been mapped onto that identity.
//!
//! The condition is met by the envelope telling the truth about its own keys,
//! which the writer guarantees: a pre-slice file has no `dedup_query_policy`
//! field and means `drop` (the only rule that ever wrote one), while a file
//! written after the field existed records the rule it used. A checkpoint whose
//! declared policy contradicts its keys is the one case no read can repair,
//! because nothing on disk then says which rule produced them.

use url::Url;

use crate::domain::page_state::Committed;
use crate::domain::page_state::Stateful;
use crate::domain::persistence::{DomainRecords, RawRecord, RecordStoreError, RecordStorePort};
use crate::domain::url_validation::{dedup_key, DedupQueryPolicy};

/// Canonical dedup form under the DEFAULT identity: strip fragments/queries,
/// unify `www.` with apex. Byte-identical to the pre-#3185 key (S3).
///
/// Test-only on purpose: production always NAMES its policy through
/// [`canonical_key_with`], so no shipping path can silently fall back to the
/// default identity while a run is configured for another one (#3185/S2).
#[cfg(test)]
pub(crate) fn canonical_key(url: &str) -> String {
    canonical_key_with(url, DedupQueryPolicy::default())
}

/// Canonical dedup form under an explicit policy (S2/S4).
///
/// THE key every record is stored and looked up under. The writer
/// (`CommitSession`) and the reader (this module) MUST derive it from the same
/// [`DedupQueryPolicy`] value, or a resumed run silently re-drives pages it
/// already has (S4).
pub(crate) fn canonical_key_with(url: &str, policy: DedupQueryPolicy) -> String {
    dedup_key(url, policy)
}

/// Normalize a host into its record-store domain key (D2): lowercase →
/// strip trailing `.` → strip leading `www.`. Scrape path keys by root-host;
/// batch path keys by seed-URL host; both converge here.
#[must_use]
pub fn normalize_domain_key(host: &str) -> String {
    let lowered = host.trim().to_ascii_lowercase();
    let stripped = lowered.strip_suffix('.').unwrap_or(&lowered);
    stripped
        .strip_prefix("www.")
        .unwrap_or(stripped)
        .to_string()
}

/// Identity of the run that last touched a record (A2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunId(String);

impl RunId {
    /// A fresh uuid v4 for this run.
    #[must_use]
    pub fn new() -> Self {
        Self(uuid::Uuid::new_v4().to_string())
    }

    /// The id as a string.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl Default for RunId {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for RunId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Compatibility loader for the export-factory path, which cannot propagate
/// a store failure. Unreadable state is logged at `error` level (never a quiet
/// warning) and the original bytes stay on disk. The resume gate calls
/// [`RecordStorePort::load_or_init`] directly so it can fail closed.
#[must_use]
pub(crate) fn load_preserving(store: &dyn RecordStorePort) -> DomainRecords {
    store.load_or_init().unwrap_or_else(|err| {
        tracing::error!(error = %err, "record store unreadable; compatibility path continues without prior state");
        DomainRecords::new()
    })
}

mod backup;

pub(crate) use backup::{preserve_abandoned_bytes, preserve_pre_migration_backup};

#[cfg(test)]
pub(crate) use backup::backup_sibling;

/// The single resume gate: drop URLs whose record is proven `COMMITTED`.
///
/// Returns the URLs still to drive plus a fresh [`RunId`] for the run this
/// decision belongs to. The skip branch is reached ONLY from records that
/// reconcile into `Stateful<RawRecord, Committed>` — never from a string
/// compare on status.
///
/// Records are looked up by canonical URL, so `www.`/apex variants of a
/// committed page share one entry (spec www/apex scenario).
///
/// `policy` is the run's ONE dedup identity value (S2): the same value the
/// record writer used for the keys it stored. Passing a different one than the
/// store was written under is how pages that are already committed get
/// re-driven, so a store records the policy it was written with and
/// [`RecordStore`](crate::infrastructure::export::RecordStore) reports the
/// mismatch before this gate ever runs (S4).
///
/// # Errors
/// [`RecordStoreError`] when the store cannot be read: the run must not
/// silently re-drive work whose committed state is unreadable.
pub fn filter_committed(
    urls: impl IntoIterator<Item = Url>,
    store: &dyn RecordStorePort,
    policy: DedupQueryPolicy,
) -> Result<(Vec<Url>, RunId), RecordStoreError> {
    let records = store.load_or_init()?;
    let original = urls.into_iter().collect::<Vec<_>>();
    let pending: Vec<Url> = original
        .iter()
        .filter(|url| !is_committed_proven(url.as_str(), &records, policy))
        .cloned()
        .collect();
    let skipped = original.len() - pending.len();
    if skipped > 0 {
        tracing::info!(
            skipped,
            pending = pending.len(),
            "resume gate: skipping COMMITTED records only"
        );
    }
    Ok((pending, RunId::new()))
}

/// Type-level skip decision: true iff the record for `url` reconstructs as
/// `Stateful<_, Committed>` (status match + D2 invariant table pass), looked up
/// under the run's dedup identity.
fn is_committed_proven(url: &str, records: &DomainRecords, policy: DedupQueryPolicy) -> bool {
    records
        .get(&canonical_key_with(url, policy))
        .cloned()
        .map(|record| Stateful::<RawRecord, Committed>::reconcile(record).is_ok())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::infrastructure::export::RecordStore;

    #[test]
    fn canonical_key_unifies_www_and_strips_queries() {
        assert_eq!(
            canonical_key("https://WWW.Example.com/a?x=1#frag"),
            "https://example.com/a"
        );
    }

    /// S3 pin: the default identity returns the exact pre-#3185 bytes. The
    /// expected values were measured on the base commit through the public
    /// `normalize_url(strip_www: true, query_policy: All)` before the slice.
    #[test]
    fn canonical_key_default_is_byte_identical_to_the_pre_slice_identity() {
        assert_eq!(DedupQueryPolicy::default(), DedupQueryPolicy::Drop);
        const CASES: [(&str, &str); 8] = [
            (
                "https://WWW.Example.com/a?x=1#frag",
                "https://example.com/a",
            ),
            (
                "https://example.com/list?page=1",
                "https://example.com/list",
            ),
            (
                "https://example.com/list?page=2&sort=asc",
                "https://example.com/list",
            ),
            ("https://example.com/", "https://example.com"),
            ("https://example.com/index.html", "https://example.com"),
            ("https://example.com/page/", "https://example.com/page/"),
            ("not-a-url", "not-a-url"),
            ("https://example.com:443/page", "https://example.com/page"),
        ];
        for (url, pre_slice) in CASES {
            assert_eq!(canonical_key(url), pre_slice, "default key for {url}");
            assert_eq!(
                canonical_key_with(url, DedupQueryPolicy::Drop),
                pre_slice,
                "explicit `drop` key for {url}"
            );
        }
        // And the opt-in really is a different identity: the query survives.
        assert_eq!(
            canonical_key_with("https://example.com/list?page=1", DedupQueryPolicy::Keep),
            "https://example.com/list?page=1"
        );
    }

    #[test]
    fn run_id_display_matches_inner() {
        let id = RunId::new();
        assert_eq!(id.to_string(), id.as_str());
    }

    // --- M3 (#1617): one backup policy, every destructive rewrite --------

    /// The `.bak` sibling EXTENDS the artifact's own extension. `state.json`
    /// -> `state.json.bak` is the shape #1587 established and every existing
    /// assertion depends on it; a `.jsonl` output must not collapse to
    /// `.json.bak` and lose its artifact identity on the way.
    #[test]
    fn backup_sibling_extends_the_existing_extension() {
        let cases = [
            ("state.json", "state.json.bak"),
            ("export.jsonl", "export.jsonl.bak"),
            (
                "crawl_checkpoint_ab12.json",
                "crawl_checkpoint_ab12.json.bak",
            ),
            ("noext", "noext.bak"),
        ];
        for (input, expected) in cases {
            let got = backup_sibling(std::path::Path::new(input));
            assert_eq!(
                got.file_name().and_then(std::ffi::OsStr::to_str),
                Some(expected),
                "backup sibling of {input}"
            );
        }
    }

    /// `preserve_abandoned_bytes` writes the caller's rejected bytes verbatim
    /// — never a re-read of the live file — and never clobbers a backup that
    /// already holds the FIRST abandoned bytes.
    #[test]
    fn preserve_abandoned_bytes_writes_rejected_bytes_once() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("abandoned.json");
        std::fs::write(&path, b"replacement bytes a concurrent writer produced").unwrap();

        // The caller passes the bytes it rejected, which differ from what is
        // on disk right now; the backup must carry the CALLER's bytes.
        preserve_abandoned_bytes(&path, b"rejected bytes", "corrupt");

        let backup = backup_sibling(&path);
        assert_eq!(
            std::fs::read_to_string(&backup).unwrap(),
            "rejected bytes",
            "backup must carry the exact rejected bytes, not a re-read"
        );

        // A second abandonment must not overwrite the first backup.
        preserve_abandoned_bytes(&path, b"later rejected bytes", "unsupported_version");
        assert_eq!(
            std::fs::read_to_string(&backup).unwrap(),
            "rejected bytes",
            "the first abandoned bytes must win over later ones"
        );
    }

    // --- triangulation: randomized status mix through the gate -----------
    // SC2: skip-set == exactly the Committed-typed subset, regardless of mix.

    mod proptest_mix {
        use super::*;
        use crate::domain::page_state::PageStatus;
        use std::collections::BTreeMap;

        /// Deterministic pseudo-random status mixes (xorshift); asserts the
        /// gate's skip set equals exactly the Committed entries for every mix.
        #[test]
        fn skip_set_equals_committed_subset_across_random_mixes() {
            const ALL_STATUSES: [PageStatus; 8] = [
                PageStatus::Discovered,
                PageStatus::Queued,
                PageStatus::Fetching,
                PageStatus::Fetched,
                PageStatus::Extracted,
                PageStatus::Processed,
                PageStatus::Exported,
                PageStatus::Committed,
            ];
            let mut seed: u64 = 0x9E3779B97F4A7C15;
            for mix in 0..32 {
                let dir = tempfile::TempDir::new().unwrap();
                let store = RecordStore::new("mix.test").with_state_dir(dir.path().to_path_buf());
                let mut expected_skipped = Vec::new();
                let mut records = BTreeMap::new();
                let mut candidates = Vec::new();
                for i in 0..8u64 {
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    let status = ALL_STATUSES[(seed % 8) as usize];
                    let url = format!("https://mix.test/p{i}");
                    candidates.push(url.clone());
                    if status == PageStatus::Committed {
                        expected_skipped.push(url.clone());
                    }
                    records.insert(
                        url.clone(),
                        RawRecord {
                            url: url.clone(),
                            canonical_url: url,
                            run_id: "r".to_string(),
                            content_hash: Some("h".to_string()),
                            attempts: 1,
                            status,
                            last_error: None,
                            output_location: Some("o".to_string()),
                            updated_at: 1,
                            degraded_reason: None,
                        },
                    );
                }
                store.save(&records).unwrap();

                let candidate_urls: Vec<Url> =
                    candidates.iter().map(|u| Url::parse(u).unwrap()).collect();
                let (pending, _) =
                    filter_committed(candidate_urls, &store, DedupQueryPolicy::default())
                        .expect("fresh store must load");

                let pending_strs: Vec<String> = pending.iter().map(Url::to_string).collect();
                assert_eq!(
                    pending_strs.len() + expected_skipped.len(),
                    8,
                    "mix {mix}: partition must be exact"
                );
                for skipped in &expected_skipped {
                    assert!(
                        !pending_strs.contains(skipped),
                        "mix {mix}: committed {skipped} must not re-drive"
                    );
                }
            }
        }
    }
}
