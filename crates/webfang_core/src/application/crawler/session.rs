//! `CrawlSession` — one validated owner for one crawl run (P6-2/RC-2 slice 1).
//!
//! A crawl run used to have no owner: per-run state was assembled in five
//! places (the engine's former direct constructor, its former task-context
//! builder, the three entry fns, CLI
//! discovery, batch), each re-deriving a subset of the knobs. `CrawlSession`
//! is the single validated run object; [`Engine`](super::engine::Engine) keeps
//! executing and receives a session instead of a knob bag
//! (`Engine::from_session`).
//!
//! Slice 1 is additive and revertible: the entry functions keep their
//! signatures and build a session internally before delegating; `EngineOptions`
//! stays compilable as a transitional view (slice 4 kept it — its deprecation
//! is a separate `type:breaking-change` act per the signed design).
#![deny(clippy::await_holding_lock)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize};
use std::sync::{Arc, RwLock};

use tokio::sync::RwLock as AsyncRwLock;
use tokio_util::sync::CancellationToken;
use wreq_util::Profile;

use crate::application::crawler::checkpoint::{
    self, BannedDomain, BincodeCheckpoint, CheckpointPath, CheckpointStore, CrawlCheckpoint,
};
use crate::application::crawler::collector::ResultsCollector;
use crate::application::crawler::content_sink::CrawlContentSink;
use crate::application::crawler::crawl_delay::{CrawlDelayPolicy, RobotsCrawlDelay};
use crate::application::crawler::crawl_task_ctx::CrawlTaskCtx;
use crate::application::crawler::origin_floor::PerOriginFloor;
use crate::application::crawler::ports;
use crate::application::pipeline::PipelineExecutor;
use crate::application::rate_limiter::SharedRateLimiter;
use crate::domain::cookie_bridge::CookieBridge;
use crate::domain::crawler_port::{RobotsPort, UrlQueuePort};
use crate::domain::downloader_factory::DownloaderFactory;
use crate::domain::downloader_port::Downloader;
use crate::domain::persistence::PersistenceMode;
use crate::domain::post_load_wait::PostLoadWait;
use crate::domain::session_port::SessionPort;
use crate::domain::{CorrelationId, CrawlerConfig, DiscoveredUrl, JsStrategy};
use crate::infrastructure::observability::log_scrape_error;

/// Identity minted once per run and shared by every unit of work.
///
/// The root [`CorrelationId`] is never persisted and never joined across runs
/// (AGENTS.md: `trace_id` is identity-within-run); `run_label` is a read-only
/// human tag for logs and traces only.
#[derive(Debug, Clone)]
pub(crate) struct CrawlIdentity {
    /// Run-root identity — every page derives a child from it.
    pub root: CorrelationId,
    /// Human-readable run tag (seed host by default); logs/traces only.
    pub run_label: String,
}

/// Persistence input for one run (D4: [`PersistenceMode`] is the SOLE input —
/// no independent checkpoint path/interval setters, the F-01/#1214 bug class).
#[derive(Debug, Clone)]
pub(crate) struct PersistencePolicy {
    /// Resolved persistence mode (pure resolver output, no IO).
    pub mode: PersistenceMode,
    /// Checkpoint loaded by [`CrawlSession::begin`] (`None` = fresh start).
    pub loaded: Option<CrawlCheckpoint>,
}

/// Transport policy for one run: how pages are fetched.
#[derive(Debug, Clone)]
pub(crate) struct TransportPolicy {
    /// Rendering strategy selecting the downloader stack.
    pub js_strategy: JsStrategy,
    /// TLS/HTTP2 fingerprint profile for the wreq layer.
    pub tls_emulation: Profile,
    /// Bypass WAF classification on the hybrid spa-detection path.
    pub ignore_waf: bool,
    /// Maximum retry attempts / backoff bounds.
    pub max_retries: u32,
    /// Base delay for exponential backoff (ms).
    pub backoff_base_ms: u64,
    /// Maximum delay for exponential backoff (ms).
    pub backoff_max_ms: u64,
    /// Hybrid Layer 2 binary name or path (#787).
    pub obscura_binary: String,
    /// Gate-certified Chrome binary (F-52-c, #1278). `None` keeps launcher
    /// auto-detection. Threaded into `with_js_strategy` like every other
    /// transport knob (added on rebase over 08eee306).
    pub chrome_binary: Option<std::path::PathBuf>,
    /// Post-load settlement wait for the chromium render path (F-52-b,
    /// #1286). Threaded into `with_js_strategy` like every other transport
    /// knob — the seam foretold in the `chrome_binary` note above.
    pub post_load_wait: PostLoadWait,
    /// Domain session pool enabled (pool itself arrives via [`CrawlPorts`]).
    pub session_pool_enabled: bool,
    /// Autoscaled concurrency from system RAM.
    pub autoscale_enabled: bool,
    /// Skip robots.txt enforcement.
    pub ignore_robots: bool,
}

/// Injected run seams: every trait object the run needs beyond configuration.
///
/// Concrete construction stays in `application::container` (D8) — the session
/// only carries `Arc<dyn …>` handles assembled by the caller.
#[derive(Clone)]
pub(crate) struct CrawlPorts {
    /// Domain session pool (built by the caller when enabled).
    pub session_pool: Option<Arc<dyn SessionPort>>,
    /// Factory building the fetch downloader for the strategy.
    pub downloader_factory: Option<Arc<dyn DownloaderFactory>>,
    /// Sink capturing every fetched page body.
    pub content_sink: Option<Arc<dyn CrawlContentSink>>,
    /// Item pipeline executor.
    pub pipeline: Option<Arc<PipelineExecutor>>,
}

/// Engine-owned execution handles consumed by [`CrawlSession::task_ctx`].
///
/// The engine keeps building its scheduler, limiter, counters, collector,
/// bridges and fetch router exactly as today; this bundle hands them to the
/// session so the shared task context is *derived* from run facts instead of
/// re-derived by the executor (D6). Assembled by [`Engine::run`](super::engine::Engine::run).
pub(crate) struct CrawlExec {
    /// Shared discovery queue.
    pub queue: Arc<dyn UrlQueuePort>,
    /// Shared rate limiter.
    pub rate_limiter: SharedRateLimiter,
    /// Total pages crawled.
    pub pages_crawled: Arc<AtomicU64>,
    /// Fetch failures observed.
    pub error_count: Arc<AtomicUsize>,
    /// Per-category error counters.
    pub error_breakdown: Arc<[AtomicUsize; 8]>,
    /// Links deferred by an UNREACHABLE robots.txt at vetting time (D4 #3137).
    pub robots_unreachable: Arc<AtomicUsize>,
    /// Results collector (cloned; the engine keeps draining its own handle).
    pub collector: ResultsCollector,
    /// Shared cookie jar.
    pub cookie_bridge: Arc<AsyncRwLock<CookieBridge>>,
    /// WAF/rate-limit banned domains.
    pub banned_domains: Arc<RwLock<Vec<BannedDomain>>>,
    /// TLS-fingerprinted robots.txt fetcher.
    pub robots_fetcher: Arc<dyn RobotsPort>,
    /// Strategy downloader (`None` = static fallback, as today).
    pub fetch_router: Option<Arc<dyn Downloader>>,
}

/// One validated crawl run: identity, config, policies and ports.
///
/// Immutable after [`CrawlSessionBuilder::build`]; the run lifecycle is
/// `begin()` → execute (`Engine::from_session` + `run`) → `finish()` (D7:
/// consuming, `#[must_use]` — a session that is never run leaks its ports).
#[must_use = "a crawl session that is never run leaks its ports"]
#[derive(Clone)]
pub(crate) struct CrawlSession {
    /// Run identity (single-minted root + log label).
    pub(crate) identity: CrawlIdentity,
    /// Target configuration (seed, depth, patterns, budgets).
    pub(crate) config: Arc<CrawlerConfig>,
    /// Persistence input + loaded resume state.
    pub(crate) persistence: PersistencePolicy,
    /// Fetch policy.
    pub(crate) transport: TransportPolicy,
    /// Injected seams.
    pub(crate) ports: CrawlPorts,
    /// Sitemap-discovered URLs injected as additional seeds (D1): drained
    /// into the queue right after the scheduler seed (`Engine::run`). Empty
    /// by default, so existing call sites keep single-seed behaviour.
    pub(crate) extra_seeds: Vec<DiscoveredUrl>,
    /// Single cancellation authority for the run (#509).
    pub(crate) cancel_token: CancellationToken,
}

/// Outcome of [`CrawlSession::begin`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BeginOutcome {
    /// Whether a persisted checkpoint was restored.
    pub resumed: bool,
    /// Whether checkpointing degraded to disabled (unwritable dir).
    pub degraded: bool,
}

/// Verdict of [`CrawlSession::finish`] over the checkpoint file.
///
/// Derived internally by `finish` (P6-2 slice 2) and surfaced in
/// [`SessionClose`]. Mirrors today's F-01 branches exactly
/// (completed → delete, interrupted → save, disabled → skip).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CheckpointAction {
    /// Run completed fully: delete the checkpoint (no stale resume).
    Delete,
    /// Run interrupted or truncated: the checkpoint was rewritten.
    Write,
    /// Run interrupted or truncated, and the rewrite FAILED.
    ///
    /// Distinct from [`Self::Write`] on purpose (#3163): reporting `Write` for
    /// a failed save told the operator the resume state was on disk when it was
    /// stale or absent. The run itself still succeeds — the pages were
    /// produced — but the verdict has to say what actually happened to the
    /// file.
    WriteFailed,
    /// Checkpointing disabled: nothing to do.
    Skip,
}

/// Outcome of [`CrawlSession::finish`]: the close facts the engine needs
/// for its close trace event. The checkpoint IO already happened here —
/// decided close verdicts are the ONLY checkpoint writers at close time;
/// the engine's `shutdown()` performs no checkpoint I/O (#1823).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SessionClose {
    /// Human-readable run tag (seed host by default).
    pub run_label: String,
    /// Verdict executed on the checkpoint file.
    pub action: CheckpointAction,
}

#[path = "session_error.rs"]
mod session_error;

pub(crate) use session_error::CrawlSessionError;

#[path = "session_builder.rs"]
mod session_builder;

pub(crate) use session_builder::CrawlSessionBuilder;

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

/// Scoped checkpoint file path for the run's seed, when checkpointing is
/// enabled (`None` = checkpointing off — same derivation as `begin()` and
/// `Engine::from_session`; single source of truth for the file location).
fn checkpoint_scoped_path(mode: &PersistenceMode, seed: &str) -> Option<PathBuf> {
    match mode {
        PersistenceMode::Checkpoint { cfg }
        | PersistenceMode::Full {
            checkpoint: cfg, ..
        } => Some(CheckpointPath::new(&cfg.dir).file_for_seed(seed)),
        PersistenceMode::Disabled | PersistenceMode::Resume { .. } => None,
    }
}

/// Transitional shim: [`TransportPolicy`] from [`EngineOptions`](crate::application::crawler::engine::EngineOptions).
///
/// Lets callers migrate one knob bag at a time; `EngineOptions` deprecation —
/// a separate `type:breaking-change` act per the signed design (#1288) —
/// removes it.
impl From<&crate::application::crawler::engine::EngineOptions> for TransportPolicy {
    fn from(options: &crate::application::crawler::engine::EngineOptions) -> Self {
        Self {
            js_strategy: options.js_strategy,
            tls_emulation: options.tls_emulation,
            ignore_waf: options.ignore_waf,
            max_retries: options.max_retries,
            backoff_base_ms: options.backoff_base_ms,
            backoff_max_ms: options.backoff_max_ms,
            obscura_binary: options.obscura_binary.clone(),
            chrome_binary: options.chrome_binary.clone(),
            post_load_wait: options.post_load_wait,
            session_pool_enabled: options.session_pool_enabled,
            autoscale_enabled: options.autoscale_enabled,
            ignore_robots: options.ignore_robots,
        }
    }
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
