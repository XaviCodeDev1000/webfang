//! Lifecycle, run and shutdown flow of the crawl engine — the signal
//! handler, run cancellation, the run sequence and its drain/summary tail,
//! extracted verbatim from `engine.rs` (file-size Ola 1, #2584). Inherent
//! methods of [`Engine`]: the child module reaches the engine's private
//! fields, and the module stays private — no re-export is needed because
//! nothing here is part of the crate's public surface.

use std::sync::Arc;
use std::time::Duration;

use tokio_util::sync::CancellationToken;
use tracing::{info, warn, Instrument};

use super::crawl_loop::CrawlTaskOutcome;
use super::Engine;
use super::{
    PauseWatchdog, ShutdownSignal, TerminationOutcome, FAILED_RUN_DRAIN_GRACE,
    LADDER_BOUNDARY_MARGIN, TERMINATION_REGISTRATION_REJECTED,
};
use crate::application::crawler::ports::TerminationSource;
use crate::application::crawler::session::{CheckpointAction, CrawlExec, SessionClose};
use crate::application::rate_limiter::SharedRateLimiter;
use crate::domain::crawler_port::UrlSource;
use crate::domain::site::RetryBudget;
use crate::domain::{CrawlError, CrawlResult, CrawlerConfig};

/// The wait ONE page pays behind another worker's per-host `not_before` (#3312).
///
/// `Duration::ZERO` today because no shared per-host gate exists yet. The day one
/// lands, this constant is where its worst-case wait goes: the bound already
/// carries the term ([`RetryBudget::with_per_host_wait`]), so the gate cannot be
/// wired without someone either setting this or leaving a zero the bound would
/// silently under-count.
const SHARED_PER_HOST_WAIT: Duration = Duration::ZERO;

impl Engine {
    /// Spawn a signal handler that sets the shutdown flag on SIGINT/SIGTERM
    /// (and, on unix, SIGHUP — XP-S-03, #1608; on Windows, the console
    /// close/logoff/shutdown events `ctrl_c()` never sees — XP-S-02, #1808).
    ///
    /// WHICH events exist is the injected [`TerminationSource`]'s business,
    /// never this method's: the platform plumbing lives in infrastructure and
    /// is reached through the port. Also fires the cancellation token (#509)
    /// so workers blocked on rate-limit or resource-governor waits abort
    /// instead of hanging. The source only *fires* it: this token stays the
    /// run's one shutdown authority — one decision per run, the property
    /// `tests_termination.rs` asserts.
    ///
    /// A REJECTED registration (the OS refused the handler) is not a
    /// termination event: the run keeps going and waits for an explicit
    /// cancel. The decision is the shared one ([`TerminationOutcome`]), the
    /// same one the CLI shutdown guard makes, and both sites say the same
    /// thing ([`TERMINATION_REGISTRATION_REJECTED`]) — #1835.
    // Supervised: the returned JoinHandle is stored by the caller and
    // aborted at shutdown — same lifecycle as `signal_handle` (#1941).
    #[allow(clippy::disallowed_methods)]
    pub(super) fn spawn_signal_handler(
        shutdown: ShutdownSignal,
        cancel: CancellationToken,
        termination_source: TerminationSource,
    ) -> tokio::task::JoinHandle<()> {
        tokio::spawn(
            async move {
                let outcome = TerminationOutcome::from_wait(termination_source.wait().await);
                match outcome {
                    TerminationOutcome::Event(name) => {
                        info!("Received {name} — initiating graceful shutdown");
                    },
                    TerminationOutcome::RegistrationRejected => {
                        // #1835: a rejected registration is NOT a termination
                        // event. The run keeps going and waits for an explicit
                        // cancel — the same answer the CLI shutdown guard
                        // gives, and the same words.
                        warn!(
                            authority = "engine",
                            "{}", TERMINATION_REGISTRATION_REJECTED
                        );
                    },
                }
                if outcome.stops_run() {
                    shutdown.store(true, std::sync::atomic::Ordering::SeqCst);
                    cancel.cancel();
                }
            }
            .in_current_span(),
        )
    }

    /// Fire the run's cancellation authority (#509).
    ///
    /// `from_session` adopts the session's token into the engine field
    /// (P6-2), so both are the same `CancellationToken`; firing the engine
    /// copy keeps the session untouched for its close-path verdicts.
    pub(super) fn cancel_run(&self) {
        self.cancel_token.cancel();
    }

    /// Clone of the engine's cancellation token (#509).
    ///
    /// Fire it to abort workers blocked on rate-limit or resource-governor
    /// waits and unblock [`run`](Self::run)'s drain — the same effect as a
    /// signal-driven shutdown, without an OS signal.
    #[must_use]
    pub fn cancel_handle(&self) -> CancellationToken {
        self.cancel_token.clone()
    }

    /// Adopt a run-scope shared rate limiter (#1428).
    ///
    /// Replaces the per-engine bucket `from_session` minted so `--delay-ms`
    /// paces across the engines of one run instead of granting every engine
    /// a fresh burst. Must be called before [`run`](Self::run) spawns any
    /// task, so no worker ever observes the minted bucket.
    pub(crate) fn set_shared_limiter(&mut self, limiter: SharedRateLimiter) {
        self.rate_limiter = limiter;
    }

    /// Run the crawl loop until completion
    ///
    /// Returns the collected URLs and error count.
    // A run is an ordered sequence of decided steps — seed, loop, drain,
    // verdict, collect, summary — and the #2313 stall propagation spent the
    // last of the line budget it had. Splitting it would hide that order
    // behind jumps, so the length is accepted here rather than paid for there.
    #[allow(clippy::too_many_lines)]
    pub async fn run(&mut self) -> Result<CrawlResult, CrawlError> {
        let config_clone = Arc::clone(&self.config);

        // Spawn signal handler for graceful shutdown
        self.signal_handle = Some(Self::spawn_signal_handler(
            Arc::clone(&self.shutdown),
            self.cancel_token.clone(),
            self.termination_source.clone(),
        ));

        // Load checkpoint state if resuming
        self.restore_checkpoint_state();

        // Seed the scheduler (pushes onto the discovery queue and pending buffer)
        self.scheduler.seed(&config_clone.seed_url).await;

        // Sitemap extra seeds (sitemap-crawl-run-parity D1): drained right
        // after the scheduler seed and before the pattern-filter early
        // return, through the queue port — enqueue-time dedup absorbs
        // seed/sitemap overlap, so the seed page is crawled exactly once.
        // Snapshotted first: no session borrow crosses the enqueue `.await`.
        let extra_seeds = self
            .session
            .as_ref()
            .map(|session| session.extra_seeds().to_vec())
            .unwrap_or_default();
        for discovered in extra_seeds {
            self.scheduler
                .queue()
                .push_prioritized(discovered, UrlSource::Sitemap)
                .await;
        }

        // Apply pattern filtering to seed — #634
        let seed_str = config_clone.seed_url.as_str().to_string();
        if !crate::application::url_filter::is_allowed(&seed_str, &config_clone) {
            info!(
                seed_url = %config_clone.seed_url,
                "Seed URL excluded by pattern filters — exiting with empty result"
            );
            return Ok(CrawlResult::empty());
        }

        let mut tasks = tokio::task::JoinSet::new();

        // Consume the run owner (P6-2 slice 4): the session derives the
        // shared task context here and renders the close verdict at the end
        // of this method. Taking it out makes a second `run()` call fail
        // typed instead of re-running with a context that has no owner.
        let session = match self.session.take() {
            Some(session) => session,
            None => {
                return Err(CrawlError::Internal(
                    "engine run without a crawl session — run() may be called only once per Engine"
                        .to_string(),
                ));
            },
        };

        // Build shared task context once — all spawned tasks share this Arc
        let task_ctx = session.task_ctx(CrawlExec {
            queue: self.scheduler.queue(),
            rate_limiter: self.rate_limiter.clone(),
            pages_crawled: Arc::clone(&self.pages_crawled),
            error_count: Arc::clone(&self.error_count),
            error_breakdown: Arc::clone(&self.error_breakdown),
            robots_unreachable: Arc::clone(&self.robots_unreachable),
            collector: self.collector.clone(),
            cookie_bridge: Arc::clone(&self.cookie_bridge),
            banned_domains: Arc::clone(&self.banned_domains),
            robots_fetcher: Arc::clone(&self.robots_fetcher),
            fetch_router: self.fetch_router.clone(),
        });

        // Progress tracking start (issue #356 Fase 4)
        let start = std::time::Instant::now();

        // Bound every worker wait (#509, #3266): one page's whole RETRY LADDER,
        // taken from the transport that built the downloader (never re-typed
        // here), plus the pacing wait and a strict margin. The post-fetch
        // pipeline rides on the ladder slack (residual risk on
        // `worker_wait_bound`, #2338).
        let retry_budget = RetryBudget::new(
            session.transport.max_retries,
            session.transport.backoff_base_ms,
            session.transport.backoff_max_ms,
        )
        .with_per_host_wait(SHARED_PER_HOST_WAIT);
        let worker_wait_bound = Self::worker_wait_bound(&config_clone, &retry_budget);

        // A stall is captured here and reported after the drain.
        let loop_result = self
            .crawl_loop(
                &mut tasks,
                &task_ctx,
                start,
                worker_wait_bound,
                PauseWatchdog::from_config(&config_clone),
            )
            .await;

        // Wait for remaining tasks — bounded, then abort stragglers, so a
        // shutdown can never hang on a blocked worker (#509). A FAILED loop
        // gets only the short grace (#2338): `cancel_run` already fired and
        // the failure reason is known, so the wedged worker must not cost a
        // second full bound before the error surfaces.
        let drain_bound = if loop_result.is_err() {
            FAILED_RUN_DRAIN_GRACE
        } else {
            worker_wait_bound
        };
        self.drain_tasks(&mut tasks, drain_bound).await;

        // Drop task_ctx so all cloned Senders inside CrawlTaskCtx are released.
        // Without this, collect() hangs forever — the mpsc channel stays open
        // because a Sender clone inside the Arc<CrawlTaskCtx> is still alive.
        drop(task_ctx);

        // A stalled loop is a FAILED run (#2313); the checkpoint stays for resume.
        // #2338: the failure carries the results the crawl DID collect, so the
        // caller can persist them instead of discarding completed work.
        if let Err(loop_err) = loop_result {
            return Err(self.fail_run_with_partials(loop_err).await);
        }

        // Final checkpoint verdict: a fully-completed crawl (no shutdown, no
        // pending work left, not truncated by max_pages) deletes its
        // checkpoint (F-01) so the next identical run reproduces the same
        // output set instead of resuming stale state. Interrupted or
        // truncated runs keep the file for resume. Checkpoint I/O belongs
        // exclusively to decided verdicts — the periodic and signal saves in
        // the crawl loop, and the close decision executed inside
        // `CrawlSession::finish` (P6-2). `shutdown()` performs no checkpoint
        // I/O, so no handle needs neutralizing here (issue #1823).
        let completed_fully = !self.shutdown.load(std::sync::atomic::Ordering::SeqCst)
            && !self.scheduler.has_pending_work()
            && !self.collector.is_full(self.config.max_pages);
        let close = session
            .finish(completed_fully, async || {
                self.build_checkpoint_state().await
            })
            .await;

        // Collect results via mpsc channel — now all Senders are dropped,
        // so the receiver worker will drain and terminate. A panicked
        // collector worker destroyed the pages it owned, so the run FAILS
        // instead of reporting an empty success (#3163).
        let summary = self.collect_result_summary().await?;
        let total_pages = summary.total_pages;
        let errors = summary.errors;

        // Structured crawl summary (issue #356 Fase 4, error breakdown #374)
        self.log_crawl_summary(total_pages, errors, start);
        // P6-2: the session close carries the run label and the F-01
        // verdict so `--trace-file` shows what happened to resume state.
        self.log_session_close(&close, total_pages);

        Ok(summary)
    }

    /// Emit the session close event for a decided close (#3163).
    ///
    /// Extracted from [`run`](Self::run) so the event itself is testable:
    /// the checkpoint count an operator reads has to include the close-time
    /// write, which happens inside `CrawlSession::finish` and outside the
    /// engine's own counter.
    ///
    /// NOTE: the message stays distinct from the canonical `crawl completed`
    /// summary — the benchmark aggregator keys on that message and a second
    /// line with the same message but fewer numeric fields breaks its parse
    /// (P6-2 slice 1 CI).
    pub(super) fn log_session_close(&self, close: &SessionClose, total_pages: usize) {
        let checkpoint_action = match close.action {
            CheckpointAction::Delete => "deleted",
            CheckpointAction::Write => "wrote",
            // #3163: a failed close-time write is its own outcome. The old
            // shape reported "wrote" for it, so a run whose resume state never
            // reached the disk looked exactly like one that saved correctly.
            CheckpointAction::WriteFailed => "failed",
            CheckpointAction::Skip => "skipped",
        };
        info!(
            run_label = %close.run_label,
            checkpoint_action = %checkpoint_action,
            // Counted together with the engine's own failed saves: the close
            // write belongs to the verdict, and the engine's counter alone
            // paired `checkpoint_action = "failed"` with
            // `checkpoint_save_failures = 0` in the same event (#3163).
            checkpoint_save_failures = self.checkpoint_write_failures()
                + usize::from(close.action == CheckpointAction::WriteFailed),
            total_pages = total_pages,
            "crawl session closed"
        );
    }

    /// Collect what the run completed and wrap `err` so the partial results
    /// travel with the failure (#2338).
    ///
    /// The caller already drained the worker set and dropped the task context
    /// before this runs, so the collector's senders are gone and `collect()`
    /// terminates. The run stays FAILED: the payload does not soften the class
    /// (matrix row 34), and the checkpoint keeps for resume because the
    /// session verdict after the loop never executes on this return.
    ///
    /// The summary event is deliberately NOT the canonical `crawl completed`
    /// message — the benchmark aggregator keys on that message and a failed
    /// run must not look like a completed one.
    pub(super) async fn fail_run_with_partials(&mut self, err: CrawlError) -> CrawlError {
        let partial = match self.collect_result_summary().await {
            Ok(partial) => partial,
            // The partial results died with the collector worker: the run is
            // already failing, and this must not turn into a second silent
            // empty summary (#3163).
            Err(collector_err) => {
                warn!(
                    reason = %err,
                    collector = %collector_err,
                    "crawl failed and its collected pages were lost"
                );
                return CrawlError::Internal(format!(
                    "{err} — and the collected pages were lost: {collector_err}"
                ));
            },
        };
        warn!(
            collected = partial.total_pages,
            reason = %err,
            "crawl ended early — partial results travel with the failure"
        );
        CrawlError::PartialRun {
            message: err.to_string(),
            partial: Box::new(partial),
        }
    }

    /// Bound every worker wait (#509, #3266): ONE page's whole retry ladder,
    /// plus the pacing wait, plus a strict margin over the ladder.
    ///
    /// The longest legitimate wait is not one fetch and not a fixed grace: the
    /// fetch layer may start `1 + max_retries` attempts, each capped by its own
    /// timeout, with a wait between them that a `429` can push to the whole
    /// scraping ceiling. A page that spends that whole budget and is then
    /// ANSWERED is a slow page, not a wedged worker — and until #3266 this bound
    /// did not see the ladder at all, so a run that was inside its own retry
    /// budget was killed as `crawl stalled` (30 s * 2 + 10 s = 70 s here against
    /// a 127 s ladder at the production defaults).
    ///
    /// #3266 fixed the shape and still under-counted the number twice over: the
    /// sum it read was the exponential `1 + 2 + 4` s, which a 429-heavy page
    /// never sleeps, and it never charged the 403 UA-rotation request, which
    /// consumes attempt 0 without `continue`-ing the loop. #3293 bounded
    /// `Retry-After` and made the real wait computable, so the ladder here is
    /// `5 * 30 s + 3 * 10 s` = 180 s at production defaults: 4 attempts plus the
    /// rotation, and waits that are each the larger of the exponential step and
    /// the header's ceiling.
    ///
    /// This is a WALL-CLOCK bound for one page in one run, not a request budget:
    /// redirect hops inside one attempt, cross-run `--resume` re-drives and the
    /// MCP one-fetch deadline are outside it (see [`RetryBudget::ladder_ceiling`]).
    ///
    /// Every term comes from a single source: the ladder arithmetic is
    /// [`RetryBudget`]'s, the same rule the downloader sleeps by, and the budget
    /// itself is the run's transport policy — the exact knobs the downloader was
    /// built with. This function owns no retry literal.
    ///
    /// # What the two retired constants were really covering
    ///
    /// The previous shape was `max(timeout_secs, delay_ms/1000) *
    /// FETCH_TIMEOUT_PHASES + SHUTDOWN_GRACE_SECS` (70 s by default). Both
    /// constants are gone; neither reasoning died with them.
    ///
    /// - `FETCH_TIMEOUT_PHASES = 2` stood for **two SEQUENTIAL timeout phases of
    ///   ONE attempt**: when it was measured (an unreachable host took 47 s end
    ///   to end with a 30 s request timeout) the connect cap and the request
    ///   timeout added up, so the bound had to cover their sum, and a bound of
    ///   `30 + grace` aborted a whole crawl over one slow address. That shape no
    ///   longer exists: `.timeout()` is the TOTAL request ceiling and
    ///   `.connect_timeout()` is nested INSIDE it
    ///   (`infrastructure/downloader/fetch_router.rs`) — a single attempt can
    ///   never spend both, so connecting is never added to the ceiling here. The
    ///   additive dimension that DOES exist is the retry ladder, which this
    ///   constant never counted: [`RetryBudget::ladder_ceiling`] counts attempts,
    ///   not phases.
    /// - `SHUTDOWN_GRACE_SECS = 10` covered three things, and each is now paid
    ///   for by name. (1) The rate-limit token wait: `config.delay_ms`, added
    ///   explicitly below because a worker pays pacing once, before its first
    ///   attempt. (2) The slack between a phase's deadline firing and the worker
    ///   observing it, which is why the phases were summed rather than taken at
    ///   face value: it is now covered by [`LADDER_BOUNDARY_MARGIN`] plus the
    ///   unused tail of every attempt that finished before its ceiling. (3) The
    ///   post-fetch pipeline: it is deliberately NOT given its own additive
    ///   allowance (#2338) — it is CPU-bound `spawn_blocking` work on an
    ///   already-fetched body, normally far faster than the ladder slack it
    ///   rides on, and inventing a pipeline constant without a measurement would
    ///   be fabrication. The documented residual risk stands: a pipeline that
    ///   outlives the whole ladder is classified as a stall and fails the run,
    ///   surfaced as such by [`Self::stalled`], never silently.
    pub(super) fn worker_wait_bound(config: &CrawlerConfig, retry: &RetryBudget) -> Duration {
        retry
            .ladder_ceiling(Duration::from_secs(config.timeout_secs))
            .saturating_add(Duration::from_secs(config.delay_ms / 1000))
            .saturating_add(LADDER_BOUNDARY_MARGIN)
    }

    /// Record how this crawl run ended on its own `crawl_site*` span
    /// (#1610, OBS-H7).
    ///
    /// `#[instrument]` can only see arguments, so the verdict a caller cares
    /// about — did the run finish, and was it interrupted — is declared
    /// `Empty` on the span and recorded here, where the engine knows all
    /// three. Cancellation wins over the returned `Result` on purpose: an
    /// interrupted crawl still returns `Ok` (the pages collected so far are
    /// the run's result), and reporting that as a clean `ok` is exactly the
    /// "0 pages for nobody's known reason" gap this field closes.
    pub(super) fn record_run_outcome(&self, result: &Result<CrawlResult, CrawlError>) {
        let outcome = if self.cancel_token.is_cancelled() {
            "cancelled"
        } else {
            match result {
                Ok(_) => "ok",
                Err(CrawlError::Cancelled) => "cancelled",
                Err(_) => "error",
            }
        };
        tracing::Span::current().record("outcome", outcome);
    }

    /// Drain spawned tasks with a bounded wait, aborting any stragglers so a
    /// shutdown can never hang on a blocked worker (#509).
    ///
    /// Graceful path: cancellation fires upstream, workers parked on
    /// rate-limit/governor waits return [`CrawlError::Cancelled`] promptly,
    /// and the drain finishes well within `bound`. `bound` only bites when a
    /// worker is genuinely wedged (e.g. a fetch ignoring its own timeout).
    async fn drain_tasks(
        &mut self,
        tasks: &mut tokio::task::JoinSet<CrawlTaskOutcome>,
        bound: Duration,
    ) {
        let drained = tokio::time::timeout(bound, async {
            while let Some(joined) = tasks.join_next_with_id().await {
                let (id, result) = super::crawl_loop::split_join(joined);
                self.record_completion(id, result);
            }
        })
        .await
        .is_ok();

        if !drained {
            let remaining = tasks.len();
            warn!(
                remaining_tasks = remaining,
                bound_secs = bound.as_secs(),
                "task drain timed out — aborting remaining workers"
            );
            tasks.abort_all();
            while let Some(joined) = tasks.join_next_with_id().await {
                let (id, result) = super::crawl_loop::split_join(joined);
                self.record_completion(id, result);
            }
        }
    }

    /// Graceful shutdown — drop the collector sender, receiver drains remaining items
    ///
    /// Performs NO checkpoint I/O: every write/delete was already executed by
    /// a decided verdict (crawl-loop periodic/signal saves, and the close
    /// decision executed by `CrawlSession::finish`).
    /// Undecided paths — a seed rejected by pattern filters, or `run()`
    /// returning `Err` — must not invent a checkpoint here (#1823).
    pub async fn shutdown(mut self) {
        // Unblock any worker still parked on a rate-limit/governor wait (#509).
        self.cancel_run();

        // Abort signal handler to prevent the runtime from hanging
        if let Some(handle) = self.signal_handle.take() {
            handle.abort();
        }

        // Same for the RAM autoscale probe (#1941): an unowned 5s poll loop
        // would outlive the crawl and keep the runtime busy.
        if let Some(handle) = self.autoscale_handle.take() {
            handle.abort();
        }

        info!("Engine shutdown complete");
    }
}
