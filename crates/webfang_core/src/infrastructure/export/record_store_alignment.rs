//! Re-keying a loaded store under the run's dedup identity (#3185, S4).
//!
//! A store records the dedup query policy that produced its keys, and a run
//! under another policy must find the pages it already has. The alignment is
//! pure; the report is one event per store instance, because the alignment is
//! recomputed on every load until a write persists it.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use tracing::{info, warn};

use crate::domain::exporter::DomainRecords;
use crate::domain::page_state::PageStatus;
use crate::domain::url_validation::DedupQueryPolicy;

/// What aligning a loaded store with the run's dedup identity did (#3185, S4).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct PolicyAlignment {
    /// Records whose stored key was produced by another policy and recomputed.
    pub(super) rekeyed: usize,
    /// Records that collapsed into a key another record already held. Possible
    /// only when the active identity loses information (`keep` -> `drop`).
    pub(super) merged: usize,
}

impl PolicyAlignment {
    /// True when the records were already keyed under the active identity.
    pub(super) fn is_empty(self) -> bool {
        self.rekeyed == 0 && self.merged == 0
    }
}

/// Re-key `records` under `active` — THE S4 migration, in memory.
///
/// A store records the policy that produced its keys. A run under another
/// policy looks a page up under the key IT computes from the page's own `url`,
/// which still carries the query the old policy dropped; re-keying here is what
/// makes `--resume` find the pages it already has instead of re-driving them.
/// The caller persists the re-keyed map on its next write, and the envelope
/// then records the active policy truthfully. Nothing is discarded except on a
/// collision:
///
/// Collisions happen only when the active identity LOSES information (`keep` ->
/// `drop`: two query variants become one document). A terminal record outranks a
/// fresher non-terminal one; a tie keeps the first in the store's deterministic
/// key order, so two runs over the same bytes always agree.
#[must_use]
pub(super) fn align_records(
    records: DomainRecords,
    active: DedupQueryPolicy,
) -> (DomainRecords, PolicyAlignment) {
    let mut aligned = DomainRecords::new();
    let mut alignment = PolicyAlignment::default();
    for (stored_key, mut record) in records {
        let key = crate::application::resume::canonical_key_with(&record.url, active);
        if key != stored_key {
            alignment.rekeyed += 1;
            record.canonical_url = key.clone();
        }
        match aligned.entry(key) {
            std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert(record);
            },
            std::collections::btree_map::Entry::Occupied(mut slot) => {
                alignment.merged += 1;
                // A terminal record outranks a fresher non-terminal one: losing
                // a COMMITTED record re-drives and re-exports a page the
                // operator already paid for (#3185, S4).
                let keep_new = match (record.status, slot.get().status) {
                    (PageStatus::Committed, other) if other != PageStatus::Committed => true,
                    (other, PageStatus::Committed) if other != PageStatus::Committed => false,
                    _ => record.updated_at > slot.get().updated_at,
                };
                if keep_new {
                    slot.insert(record);
                }
            },
        }
    }
    (aligned, alignment)
}

/// Report the in-memory re-key ONCE per store instance (#3185, S4).
///
/// The alignment is recomputed on every load until a write persists it, so the
/// flag keeps a run with N loads from logging N times. `merged` is the one
/// lossy outcome: the active identity cannot tell those records apart, so it
/// gets a `warn` naming the count. Nothing here fails the run — the records
/// themselves are preserved or merged, never silently re-driven.
pub(super) fn report_alignment_once(
    reported: &AtomicBool,
    alignment: PolicyAlignment,
    stored: DedupQueryPolicy,
    active: DedupQueryPolicy,
    path: &Path,
    records: usize,
) {
    if alignment.is_empty() || reported.swap(true, Ordering::Relaxed) {
        return;
    }
    if alignment.merged > 0 {
        warn!(
            path = %path.display(),
            stored_dedup_query_policy = stored.as_str(),
            active_dedup_query_policy = active.as_str(),
            rekeyed_records = alignment.rekeyed,
            merged_records = alignment.merged,
            records,
            // Both labels live in the message too: an operator grepping a
            // plain-text log must find the change without a JSON parser.
            "the active dedup identity (stored={stored}, active={active}) collapses \
             {merged} stored record(s) into a key another record already holds; \
             the older output reference is dropped",
            stored = stored.as_str(),
            active = active.as_str(),
            merged = alignment.merged,
        );
    }
    info!(
        path = %path.display(),
        stored_dedup_query_policy = stored.as_str(),
        active_dedup_query_policy = active.as_str(),
        rekeyed_records = alignment.rekeyed,
        merged_records = alignment.merged,
        records,
        "record store keys were produced by a different dedup identity \
         (stored={stored}, active={active}); {rekeyed} key(s) re-keyed in memory \
         so --resume matches them, and the next write persists the alignment",
        stored = stored.as_str(),
        active = active.as_str(),
        rekeyed = alignment.rekeyed,
    );
}
