//! The per-run resume context: the store, this run's identity, and the ONE
//! dedup policy the writer and the resume gate both use (#3185, S2/S4).

use tokio_util::sync::CancellationToken;

use crate::application::resume::RunId;
use crate::domain::page_state::PageStatus;
use crate::domain::persistence::RecordStorePort;
use crate::domain::url_validation::DedupQueryPolicy;

/// Per-run resume/commit context handed to the export functions (D5 seams):
/// the record store, this run's identity, and the skip-policy switch. With
/// `resume = false` the gate never consults prior history (A2/E10).
pub struct ResumeContext<'a> {
    pub(crate) store: &'a dyn RecordStorePort,
    pub(crate) run_id: RunId,
    pub(crate) resume: bool,
    /// THE rule (#3185, S2/S4): the record key [`CommitSession`](super::CommitSession) writes and the
    /// key the resume gate looks up come from the SAME [`DedupQueryPolicy`].
    pub(crate) dedup_query_policy: DedupQueryPolicy,
    pub(crate) cancel: Option<&'a CancellationToken>,
    /// Test-only observer fired after every record-store save with the
    /// persisted status (ordering proof: EXPORTED strictly before COMMITTED).
    pub(crate) persist_observer: Option<&'a dyn Fn(PageStatus)>,
}

impl<'a> ResumeContext<'a> {
    /// A context for `store`: fresh [`RunId`], no skipping, the DEFAULT identity.
    ///
    /// Test-only. A shipping path that built this instead of
    /// [`Self::for_store`] would key records with the default identity while the
    /// run is configured for another one — the S2 defect — so production
    /// derives the identity from the store via [`Self::for_store`].
    #[cfg(test)]
    #[must_use]
    pub fn new(store: &'a dyn RecordStorePort) -> Self {
        Self::base(store, DedupQueryPolicy::default())
    }

    /// The unarmed context for `store` under `dedup_query_policy`.
    fn base(store: &'a dyn RecordStorePort, dedup_query_policy: DedupQueryPolicy) -> Self {
        Self {
            store,
            run_id: RunId::new(),
            resume: false,
            dedup_query_policy,
            cancel: None,
            persist_observer: None,
        }
    }

    /// The context for `store`, under the store's OWN dedup identity
    /// (#3339) — THE only production-correct construction, and why the
    /// field stays private: the key written and the key looked up are one
    /// value, derived here so no caller can hand in a mismatched policy.
    #[must_use]
    pub fn for_store(store: &'a dyn RecordStorePort) -> Self {
        Self::base(store, store.dedup_query_policy())
    }

    /// Enable `--resume` semantics: skip ONLY `COMMITTED`-proven records.
    #[must_use]
    pub fn with_resume(mut self, resume: bool) -> Self {
        self.resume = resume;
        self
    }

    /// Observe cooperative cancellation between items (drain-before-final-
    /// persist: the in-flight item always completes its full D3 sequence).
    #[must_use]
    pub fn observing_cancel(mut self, token: &'a CancellationToken) -> Self {
        self.cancel = Some(token);
        self
    }

    /// Test-only observer hook for the PR5 crash-matrix ordering proof
    /// (asserts EXPORTED persists strictly before COMMITTED). Unused until
    /// the harness lands.
    #[allow(dead_code)]
    #[must_use]
    pub(crate) fn with_persist_observer(mut self, f: &'a dyn Fn(PageStatus)) -> Self {
        self.persist_observer = Some(f);
        self
    }
}
