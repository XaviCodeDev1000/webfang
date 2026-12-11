//! Checkpoint lifecycle for the crawl engine — builders, save/restore path
//! and periodic saving, extracted verbatim from `engine.rs` (file-size Ola 1,
//! #2584). Inherent methods of [`Engine`]: the child module reaches the
//! engine's private fields, and the module stays private — no re-export is
//! needed because nothing here is part of the crate's public surface.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU64;
use std::sync::RwLock;

use tracing::{debug, info, instrument, warn};

use super::Engine;
use crate::application::crawler::checkpoint::{
    log_checkpoint_save, persist_checkpoint_state, BannedDomain, BincodeCheckpoint, CheckpointPath,
    CheckpointStore, CrawlCheckpoint, CURRENT_CHECKPOINT_VERSION,
};
use crate::application::crawler::crawl_scheduler::CrawlScheduler;
use crate::application::crawler::progress::CrawlProgress;
use crate::domain::result::ResumeStats;

/// The resume decision a LOADED checkpoint implies, as the counts the user
/// reads (#3097 / T4).
///
/// One rule, stated once: only `visited ∩ settled` and attempt-capped URLs
/// (#3314) may be skipped, every other dispatched URL is re-driven, and the
/// restored frontier drops the settled and capped URLs.
/// [`Engine::restore_checkpoint_state`] applies that same rule to the
/// scheduler; this function expresses it as numbers so the resume notice and
/// the "resume decision" event cannot describe different decisions.
///
/// `None` when the checkpoint carries no dispatched URL: a fresh run (or a run
/// that created an empty checkpoint) resumed from nothing, and reporting zeroes
/// would claim a resume that never happened.
pub(crate) fn resume_stats(
    cp: &CrawlCheckpoint,
    max_transient_attempts: u32,
) -> Option<ResumeStats> {
    if cp.visited.is_empty() {
        return None;
    }
    let capped: HashSet<&String> = cp
        .transient_attempts
        .iter()
        .filter(|(_, count)| **count >= max_transient_attempts)
        .map(|(url, _)| url)
        .collect();
    let skipped = cp
        .visited
        .iter()
        .filter(|url| cp.settled.contains(*url) || capped.contains(url))
        .count();
    Some(ResumeStats {
        skipped,
        settled: cp.settled.len(),
        capped: cp
            .visited
            .iter()
            .filter(|url| capped.contains(*url) && !cp.settled.contains(*url))
            .count(),
        re_driving: cp.visited.len() - skipped,
        queued: cp
            .queued
            .iter()
            .filter(|url| !cp.settled.contains(*url) && !capped.contains(url))
            .count(),
    })
}

impl Engine {
    /// Unified persistence — wraps `with_checkpoint` when `PersistenceMode` enables checkpointing.
    ///
    /// `Checkpoint` and `Full` variants configure periodic checkpointing via
    /// `with_checkpoint`; `Disabled` and `Resume` leave checkpoint disabled.
    /// On IO error creating the checkpoint directory, `with_checkpoint` logs
    /// `error!` and disables checkpoint without failing the crawl (CRC32
    /// atomic guarantees preserved).
    pub fn with_persistence(self, mode: crate::domain::persistence::PersistenceMode) -> Self {
        if let Some(cfg) = mode.checkpoint_cfg() {
            self.with_checkpoint(cfg.interval, cfg.dir.clone())
        } else {
            self
        }
    }

    /// Enable checkpoint persistence with the given interval and base directory.
    ///
    /// The checkpoint file is scoped per seed URL
    /// (`crawl_checkpoint_<seed-hash>.json`, F-01) so concurrent `--resume`
    /// runs for different sites sharing one base dir cannot collide.
    /// If the checkpoint directory cannot be created, checkpointing is disabled
    /// and an error is logged — the engine will NOT silently pretend to
    /// checkpoint while every save fails.
    #[instrument(skip(self), fields(interval = interval, base_dir = %base_dir.display()))]
    pub fn with_checkpoint(mut self, interval: u64, base_dir: PathBuf) -> Self {
        let cp_path = CheckpointPath::new(&base_dir);
        if let Err(e) = cp_path.ensure_dir() {
            tracing::error!(
                error = %e,
                path = %base_dir.display(),
                "checkpoint dir creation failed — disabling checkpoint"
            );
            return self;
        }

        let scoped = cp_path.file_for_seed(self.config.seed_url.as_str());
        self.load_checkpoint_state(&scoped);

        self.checkpoint_path = Some(scoped);
        self.checkpoint_interval = interval;
        self
    }

    /// Load the scoped checkpoint into `checkpoint_state`, starting fresh when
    /// absent or corrupt (F-01 scoping keeps concurrent sites disjoint).
    #[instrument(skip(self), fields(path = %path.display()))]
    fn load_checkpoint_state(&mut self, path: &Path) {
        match self.checkpoint_store.load(path) {
            Some(cp) => {
                info!(
                    "Resuming from checkpoint: {} visited, {} pages",
                    cp.visited.len(),
                    cp.pages_crawled
                );
                self.checkpoint_state = Some(cp);
            },
            None => {
                // Same `None` breadth as the session loader: missing, corrupt
                // or discarded-version (the discard warns with the path,
                // #1587) — never claim no file was found.
                warn!("No usable checkpoint found, starting fresh");
                self.checkpoint_state = Some(CrawlCheckpoint::new());
            },
        }
    }

    /// Save the current checkpoint to disk (non-blocking wrapper).
    ///
    /// Returns whether the state reached the disk, and counts every failure on
    /// [`Self::checkpoint_write_failures`]. A failed save is deliberately NOT
    /// fatal (#3163): the crawl keeps producing pages, and what must never
    /// happen is the old shape — the `Result` discarded, one `error!` line, and
    /// a close verdict that still claimed a write.
    pub(crate) async fn save_checkpoint(&self) -> bool {
        let Some(path) = &self.checkpoint_path else {
            return true;
        };
        let state = self.build_checkpoint_state().await;
        let saved = self.persist_checkpoint(state, path).await;
        if !saved {
            // A statistics counter, not a synchronization point: no reader
            // orders anything on it, and `fetch_add` is atomic on its own, so
            // `Relaxed` cannot under-report a concurrent failure.
            self.checkpoint_failures
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        saved
    }

    /// How many checkpoint saves this run could not write (#3163).
    #[must_use]
    pub(crate) fn checkpoint_write_failures(&self) -> usize {
        self.checkpoint_failures
            .load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Snapshot the current engine state into a checkpoint.
    pub(crate) async fn build_checkpoint_state(&self) -> CrawlCheckpoint {
        let visited_set: HashSet<String> = self.scheduler.snapshot_visited();
        let settled_set: HashSet<String> = self.scheduler.snapshot_settled();
        let pages = self
            .pages_crawled
            .load(std::sync::atomic::Ordering::Relaxed);
        // Recovered like every other read of this lock (#3163): defaulting to
        // an empty list would quietly erase the bans this run recorded.
        let banned = self
            .banned_domains
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        CrawlCheckpoint {
            visited: visited_set,
            // The terminal verdicts of this run: a resume must not retry them,
            // while every other visited URL has to be driven again (#3079).
            settled: settled_set,
            transient_attempts: self.scheduler.snapshot_transient_attempts(),
            // Bounded by the run's own budget (#1234 / F-39). The frontier is an
            // execution artefact, not a site map: a crawl never visits more than
            // max_pages, so anything past that is dead weight by definition, and an
            // unbounded frontier made every later --resume drain a stale list first
            // because max_pages was never part of the checkpoint.
            queued: self
                .scheduler
                .snapshot_pending_bounded(self.config.max_pages)
                .await,
            pages_crawled: pages,
            banned_domains: banned,
            version: CURRENT_CHECKPOINT_VERSION,
        }
    }

    /// Persist a checkpoint on a blocking thread, logging the outcome.
    ///
    /// Returns whether the state reached the disk — the caller decides what a
    /// failure means, and every caller must say something (#3163).
    async fn persist_checkpoint(&self, state: CrawlCheckpoint, path: &std::path::Path) -> bool {
        let outcome =
            persist_checkpoint_state(BincodeCheckpoint::new(), state, path.to_path_buf()).await;
        log_checkpoint_save(outcome)
    }

    /// Load checkpoint state if resuming (visited, queued, banned domains and
    /// the durable page counter — #1843).
    ///
    /// Truthful resume (#3079): [`CrawlCheckpoint::visited`] is marked at
    /// DISPATCH by `CrawlScheduler::next_url`, so it is not evidence that a
    /// page was processed — a page still in memory when the process died was
    /// never exported. Only the URLs that are ALSO in
    /// [`CrawlCheckpoint::settled`] have a terminal verdict and may be
    /// restored as visited (skipped); every other visited URL is re-driven,
    /// because its page has to be produced again. The restored frontier is
    /// filtered the same way, and the verdicts go back into the scheduler so
    /// later saves of this run never lose them. Transient counts (#3314)
    /// restore only for dispatched, unsettled URLs: a count outside
    /// `visited` can never resolve and would pin the checkpoint forever.
    pub(crate) fn restore_checkpoint_state(&mut self) {
        let Some(cp) = &self.checkpoint_state else {
            return;
        };

        // `visited ∩ settled` plus attempt-capped URLs (#3314): the only
        // URLs a resume may skip.
        let settled = cp.settled.clone();
        let capped: HashSet<String> = cp
            .transient_attempts
            .iter()
            .filter(|(_, count)| **count >= self.config.max_transient_attempts)
            .map(|(url, _)| url.clone())
            .collect();
        let done: HashSet<String> = cp
            .visited
            .intersection(&settled)
            .chain(cp.visited.intersection(&capped))
            .cloned()
            .collect();
        // #3314 review: a transient count whose URL was never dispatched
        // (absent from `visited`) or already settled can never resolve — no
        // run will re-drive it, so no success, settle or cap will clear it.
        // Restored verbatim it would pin `has_transient_attempts` true
        // forever and the checkpoint would survive a completed crawl.
        let resolvable_counts: HashMap<&String, u32> = cp
            .transient_attempts
            .iter()
            .filter(|(url, _)| cp.visited.contains(*url) && !settled.contains(*url))
            .map(|(url, count)| (url, *count))
            .collect();
        let pruned_count = cp.transient_attempts.len() - resolvable_counts.len();
        let re_driving_count = cp.visited.len().saturating_sub(done.len());
        let queued: Vec<String> = cp
            .queued
            .iter()
            .filter(|url| !settled.contains(*url) && !capped.contains(*url))
            .cloned()
            .collect();
        // The log is unconditional: a checkpoint that was LOADED is by
        // definition a resume, so there is nothing to gate. The earlier
        // `has_state` guard existed only to hide the event for an empty
        // checkpoint, and a branch that shapes nothing but a log line is a
        // branch no test can distinguish — the mutation gate found four
        // survivors in it (#3086 review). One event, one shape, no guard.
        Self::restore_visited(&mut self.scheduler, &done);
        Self::restore_queued(&mut self.scheduler, &queued);
        let settled_count = settled.len();
        let capped_count = capped.len();
        let mut scheduler_settled = settled;
        scheduler_settled.extend(capped.iter().cloned());
        self.scheduler.restore_settled(scheduler_settled);
        self.scheduler.restore_transient_attempts(
            resolvable_counts
                .into_iter()
                .map(|(url, count)| (url.clone(), count))
                .collect(),
        );
        // Attempt-capped URLs settle at restore (above): their counts are
        // spent, so clear them — otherwise they pin `completed_fully`
        // false and the checkpoint survives a completed crawl (#3314
        // review).
        for url in &capped {
            self.scheduler.clear_transient_attempt(url);
        }
        Self::restore_banned(&self.banned_domains, &cp.banned_domains);
        Self::restore_pages_crawled(&self.pages_crawled, cp.pages_crawled);

        info!(
            visited = done.len(),
            settled = settled_count,
            capped = capped_count,
            pruned = pruned_count,
            re_driving = re_driving_count,
            queued = queued.len(),
            "resume decision: skip terminal and attempt-capped URLs, re-drive the rest"
        );
    }

    /// Restore the visited set from a checkpoint.
    ///
    /// Only the terminal (`visited ∩ settled`) subset is ever passed here; the
    /// caller owns the decision so this helper cannot drift from it.
    fn restore_visited(scheduler: &mut CrawlScheduler, visited: &HashSet<String>) {
        if !visited.is_empty() {
            scheduler.restore_visited(visited);
        }
    }

    /// Restore the pending frontier from a checkpoint.
    ///
    /// The list was truncated to the run's `max_pages` when it was written
    /// (#1234), so this can never re-inject an unbounded frontier. Settled
    /// URLs are filtered out by the caller: dispatching one would retry a
    /// verdict no retry can change.
    fn restore_queued(scheduler: &mut CrawlScheduler, queued: &[String]) {
        if !queued.is_empty() {
            scheduler.restore_pending(queued);
        }
    }

    /// Restore banned domains from a checkpoint.
    fn restore_banned(banned_domains: &RwLock<Vec<BannedDomain>>, cp_banned: &[BannedDomain]) {
        if !cp_banned.is_empty() {
            // A poisoned lock is recovered, so the "Restored N banned domains"
            // event below describes a restore that actually happened (#3163).
            // The previous `if let Ok(..)` form logged the same line while
            // silently keeping the empty list.
            *banned_domains
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = cp_banned.to_vec();
            info!(
                "Restored {} banned domains from checkpoint",
                cp_banned.len()
            );
        }
    }

    /// Restore the persisted page counter from a checkpoint (#1843).
    ///
    /// `build_checkpoint_state` snapshots this atomic, so a resumed run that
    /// never restored it rewrote every later checkpoint with only its own
    /// count — regressing the durable total from N to M. The store runs even
    /// for a fresh-start checkpoint (`pages_crawled == 0`): it is a no-op
    /// against the zeroed constructor atomic, and it happens before any
    /// worker spawns, so `Relaxed` suffices. The log stays quiet for the 0
    /// case, matching the sibling restore helpers.
    fn restore_pages_crawled(counter: &AtomicU64, persisted: u64) {
        counter.store(persisted, std::sync::atomic::Ordering::Relaxed);
        if persisted > 0 {
            info!(pages = persisted, "Restored pages_crawled from checkpoint");
        }
    }

    /// Periodically save a checkpoint and emit a structured progress log.
    pub(crate) async fn maybe_save_periodic_checkpoint(&self, start: std::time::Instant) {
        if self.checkpoint_interval == 0 {
            return;
        }
        let pages = self
            .pages_crawled
            .load(std::sync::atomic::Ordering::Relaxed);
        if pages == 0 || !pages.is_multiple_of(self.checkpoint_interval) {
            return;
        }
        debug!("Periodic checkpoint save at {pages} pages");
        self.save_checkpoint().await;

        // Periodic structured progress log (issue #356 Fase 4)
        let progress = CrawlProgress::new(pages, self.config.max_pages, start.elapsed());
        info!(
            pages_crawled = pages,
            max_pages = self.config.max_pages,
            progress_pct = progress.progress_pct(),
            elapsed_secs = start.elapsed().as_secs(),
            pages_per_sec = progress.pages_per_sec(),
            eta_secs = progress.eta_secs(),
            trace_id = %self.correlation_id.trace_id(),
            "crawl progress"
        );
    }
}
