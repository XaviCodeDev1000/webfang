//!
//! The [`CrawlSession`] run lifecycle — `begin`, `task_ctx` and `finish` —
//! kept one module apart from the type so `session.rs` clears the 500-line
//! split limit (AGENTS.md: "split a touched file; never widen the baseline").
//! The methods are inherent on the type declared by the parent module, so
//! every consumer path is unchanged; only the item's location moved.
#![deny(clippy::await_holding_lock)]

use std::sync::Arc;

use tokio_util::sync::CancellationToken;

use crate::application::crawler::checkpoint::{
    self, BincodeCheckpoint, CheckpointPath, CheckpointStore, CrawlCheckpoint,
};
use crate::application::crawler::crawl_delay::{CrawlDelayPolicy, RobotsCrawlDelay};
use crate::application::crawler::crawl_task_ctx::CrawlTaskCtx;
use crate::application::crawler::origin_floor::PerOriginFloor;
use crate::application::crawler::ports;
use crate::domain::persistence::PersistenceMode;
use crate::domain::{CrawlerConfig, DiscoveredUrl};
use crate::infrastructure::observability::log_scrape_error;

use super::{
    checkpoint_scoped_path, BeginOutcome, CheckpointAction, CrawlExec, CrawlIdentity, CrawlSession,
    CrawlSessionBuilder, CrawlSessionError, SessionClose,
};

impl CrawlSession {
    /// New builder (the only construction path).
    pub(crate) fn builder() -> CrawlSessionBuilder {
        CrawlSessionBuilder::default()
    }

    /// Run identity (root correlation + log label).
    pub(crate) fn identity(&self) -> &CrawlIdentity {
        &self.identity
    }

    /// Target configuration.
    pub(crate) fn config(&self) -> &Arc<CrawlerConfig> {
        &self.config
    }

    /// Sitemap-discovered additional seeds for this run (empty = single-seed).
    pub(crate) fn extra_seeds(&self) -> &[DiscoveredUrl] {
        &self.extra_seeds
    }

    /// Cancellation token clone for engine adoption (`from_session`).
    pub(crate) fn cancel_token(&self) -> CancellationToken {
        self.cancel_token.clone()
    }

    /// Open the run: ensure the checkpoint directory, load resume state, and
    /// emit the run-identity event. Runs once, before any worker spawns.
    ///
    /// An unwritable directory degrades to no-checkpoint (logged through the
    /// shared error path) instead of failing the run — the crawl still
    /// produces its result.
    pub(crate) fn begin(&mut self) -> BeginOutcome {
        let seed = self.config.seed_url.as_str().to_string();
        tracing::info!(
            correlation_id = %self.identity.root,
            trace_id = %self.identity.root.trace_id(),
            run_label = %self.identity.run_label,
            seed_url = %seed,
            "run identity",
        );
        let dir = match &self.persistence.mode {
            PersistenceMode::Checkpoint { cfg }
            | PersistenceMode::Full {
                checkpoint: cfg, ..
            } => Some(cfg.dir.clone()),
            PersistenceMode::Disabled | PersistenceMode::Resume { .. } => None,
        };
        let Some(dir) = dir else {
            return BeginOutcome {
                resumed: false,
                degraded: false,
            };
        };
        let cp_path = CheckpointPath::new(&dir);
        if let Err(e) = cp_path.ensure_dir() {
            let degraded = CrawlSessionError::CheckpointUnwritable {
                path: dir.clone(),
                reason: e,
            };
            log_scrape_error(
                &degraded,
                &seed,
                "session",
                Some(&self.identity.root),
                "checkpoint dir creation failed — disabling checkpoint",
            );
            self.persistence.mode = PersistenceMode::Disabled;
            return BeginOutcome {
                resumed: false,
                degraded: true,
            };
        }
        let scoped = cp_path.file_for_seed(&seed);
        match BincodeCheckpoint::new().load(&scoped) {
            Some(cp) => {
                let outcome = BeginOutcome {
                    resumed: true,
                    degraded: false,
                };
                tracing::info!(
                    correlation_id = %self.identity.root,
                    visited = cp.visited.len(),
                    pages = cp.pages_crawled,
                    "resuming from checkpoint",
                );
                self.persistence.loaded = Some(cp);
                outcome
            },
            None => {
                // `None` covers missing, corrupt AND discarded-version files
                // (the discard itself now warns with the path, #1587), so the
                // message must not claim no file was found.
                tracing::info!("no usable checkpoint found, starting fresh");
                BeginOutcome {
                    resumed: false,
                    degraded: false,
                }
            },
        }
    }

    /// Derive the shared task context from run facts + engine execution
    /// handles (D6). Built once per run; the wrapper set is a run fact, not
    /// an execution fact — the engine must not rebuild it per call site.
    pub(crate) fn task_ctx(&self, exec: CrawlExec) -> Arc<CrawlTaskCtx> {
        Arc::new(CrawlTaskCtx {
            config: Arc::clone(&self.config),
            correlation_id: self.identity.root.clone(),
            queue: exec.queue,
            rate_limiter: exec.rate_limiter,
            // #3138: the per-origin floor is a run fact (one period for the
            // whole crawl), minted here so every worker of this run shares it.
            origin_floor: PerOriginFloor::new(self.config.delay_ms),
            // #3138 T2: the `Crawl-delay` policy is a run fact. OFF unless the
            // operator opted in on the config, and the declared value comes
            // from the SAME robots port that vets links (no second fetch, no
            // second parse). Cloned before the port is moved into the checker.
            crawl_delay: CrawlDelayPolicy::new(
                self.config.honor_crawl_delay,
                Arc::new(crate::domain::clock::SystemClock),
                Arc::new(RobotsCrawlDelay {
                    robots: Arc::clone(&exec.robots_fetcher),
                }),
            ),
            cancel_token: self.cancel_token.clone(),
            session_pool: self.ports.session_pool.clone(),
            ignore_robots: self.transport.ignore_robots,
            robots_checker: Arc::new(ports::ProductionRobotsChecker {
                fetcher: exec.robots_fetcher,
            }),
            error_count: exec.error_count,
            error_breakdown: exec.error_breakdown,
            robots_unreachable: exec.robots_unreachable,
            pages_crawled: exec.pages_crawled,
            collector: Arc::new(ports::ProductionCollector {
                collector: exec.collector,
            }),
            cookie_bridge: exec.cookie_bridge,
            banned_domains: exec.banned_domains,
            fetcher: Arc::new(ports::ProductionPageFetcher {
                router: exec.fetch_router.clone(),
                fallback: crate::application::container::build_static_fetcher(),
            }),
            link_extractor: Arc::new(ports::ProductionLinkExtractor::new(
                crate::application::container::build_link_extractor(),
            )),
            content_sink: self.ports.content_sink.clone(),
            pipeline: self.ports.pipeline.as_ref().map(|p| {
                Arc::new(ports::ProductionPipeline {
                    executor: Arc::clone(p),
                }) as Arc<dyn ports::ContentPipeline>
            }),
        })
    }

    /// End the run: derive the F-01 verdict AND perform the checkpoint IO
    /// (P6-2 slice 2 — close-time IO ownership lives here; the engine no
    /// longer writes checkpoint state at close).
    ///
    /// Verdict table unchanged from slice 1: completed + enabled → delete,
    /// interrupted + enabled → write, disabled → skip. The write path invokes
    /// `checkpoint_snapshot` exactly once — only a Write pays for the crawl
    /// state snapshot; delete and skip never touch it. The scoped checkpoint
    /// path is derived from the persistence policy, so closing does not depend
    /// on `begin()` having run (a degraded `begin` already flipped the mode to
    /// [`PersistenceMode::Disabled`], which skips here too).
    ///
    /// One delete outcome contradicts the verdict and is reported here instead
    /// of being swallowed by the helper: a checkpoint kept because its
    /// abandoned bytes were never backed up (#3292) emits a structured close
    /// `warn!` naming the path. The verdict stays `Delete` — the close still
    /// decided to delete it; the file survived because deleting it would have
    /// destroyed the operator's only copy.
    ///
    /// Returns the run label + action for the engine's close trace event (the
    /// event itself stays in the engine: its `crawl completed` summary is the
    /// benchmark aggregator key and must not grow a sibling).
    pub(crate) async fn finish(
        self,
        completed_fully: bool,
        checkpoint_snapshot: impl AsyncFnOnce() -> CrawlCheckpoint,
    ) -> SessionClose {
        let scoped_path =
            checkpoint_scoped_path(&self.persistence.mode, self.config.seed_url.as_str());
        let action = match (completed_fully, scoped_path.is_some()) {
            (true, true) => {
                if let Some(path) = &scoped_path {
                    if checkpoint::delete_checkpoint_file(path)
                        == checkpoint::CheckpointRemoval::KeptUnbacked
                    {
                        tracing::warn!(
                            path = %path.display(),
                            "checkpoint kept after a fully-completed crawl: its unreadable bytes were never backed up"
                        );
                    }
                }
                CheckpointAction::Delete
            },
            (false, true) => {
                let mut written = true;
                if let Some(path) = scoped_path {
                    let state = checkpoint_snapshot().await;
                    let outcome =
                        checkpoint::persist_checkpoint_state(BincodeCheckpoint::new(), state, path)
                            .await;
                    written = checkpoint::log_checkpoint_save(outcome);
                }
                // The verdict reports the FILE's fate, not the intent (#3163).
                if written {
                    CheckpointAction::Write
                } else {
                    CheckpointAction::WriteFailed
                }
            },
            (_, false) => CheckpointAction::Skip,
        };
        SessionClose {
            run_label: self.identity.run_label,
            action,
        }
    }
}
