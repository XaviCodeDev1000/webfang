//! Retry-policy arithmetic for the attempt ladder, plus the run's
//! cancellation token that cuts it (T7A, #3140).
//!
//! Extracted from `wreq_downloader.rs` to keep that grandfathered file from
//! growing: a pure move, no behaviour change.

use std::time::Duration;

use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use super::cookies::ParsedRetryAfter;
use super::WreqDownloader;
use crate::domain::site::RetryBudget;

/// Outcome of the pre-retry wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BackoffWait {
    /// The full delay elapsed — the next attempt runs as usual.
    Elapsed,
    /// The run's cancellation token fired first (T7A, #3140): the caller
    /// breaks the ladder, the item concludes with the last observed status,
    /// and no further request is started. Same semantics as a cancelled
    /// pacing wait: the wait is abandoned, the work is not begun.
    Cancelled,
}

impl WreqDownloader {
    /// Share the run's cancellation token with the retry ladder (T7A, #3140).
    ///
    /// [`Self::sleep_before_retry`] cuts the backoff wait once the token
    /// fires, so a SIGINT during a 429/5xx backoff concludes the run instead
    /// of burning the remaining retry budget. The `Downloader` trait stays
    /// untouched: the token rides the concrete type, wired by
    /// `build_fetch_router`, which already receives it for the governors.
    /// Lives in this module because it exists to feed [`Self::sleep_before_retry`].
    #[must_use]
    pub(crate) fn with_cancel_token(mut self, cancel: CancellationToken) -> Self {
        self.cancel = Some(cancel);
        self
    }

    /// Has the run's cancellation token already fired? (T15, #3196)
    ///
    /// The ladder asks this before it dials, so a call cancelled by its caller
    /// — an MCP `notifications/cancelled` reaching this downloader — opens no
    /// socket at all. That is the cheap half of the same policy as
    /// [`Self::sleep_before_retry`]: the wait is abandoned AND the work the
    /// wait would have preceded is never begun.
    pub(crate) fn cancel_observed(&self) -> bool {
        self.cancel
            .as_ref()
            .is_some_and(CancellationToken::is_cancelled)
    }

    /// The ladder knobs this downloader was built with, as the domain budget.
    ///
    /// The type, not a copy of the arithmetic, is what travels: the crawl
    /// engine derives its no-progress bound from the SAME [`RetryBudget`]
    /// (#3266), so the waits a page sleeps and the ceiling that tolerates them
    /// are one rule. A private helper because the three fields stay the
    /// downloader's storage — swapping them for a `RetryBudget` field would
    /// change the constructor this module's siblings build.
    fn retry_budget(&self) -> RetryBudget {
        RetryBudget::new(self.max_retries, self.backoff_base_ms, self.backoff_max_ms)
    }

    /// The ceiling a server-requested `Retry-After` is cut to on this ladder
    /// (#3293): [`RetryBudget::retry_after_ceiling_ms`]'s composition — the
    /// domain's scraping ceiling, never above the operator's own exponential
    /// cap — read from the SAME budget the crawl engine bounds this downloader
    /// with, so the clamp and the bound cannot be two rules.
    pub(super) fn retry_after_ceiling_ms(&self) -> u64 {
        self.retry_budget().retry_after_ceiling_ms()
    }

    /// The `Retry-After` reading of a response (#3293, #3313): the header
    /// parsed by [`cookies::parse_retry_after_ms`] and cut at
    /// [`Self::retry_after_ceiling_ms`]. The reading carries both sides of
    /// the cut — what the server asked and what the ladder honored — for
    /// the instrumentation record. The ONE place the fetch path turns a
    /// response into a wait; split out so the clamp chain (header → honoured
    /// value → scheduled delay) is drivable without a socket budget.
    pub(super) fn retry_after_ms(&self, response: &wreq::Response) -> ParsedRetryAfter {
        super::cookies::parse_retry_after_ms(response, self.retry_after_ceiling_ms())
    }

    /// The per-retry structured record (#3313 phase 1): what the server
    /// asked, what the ladder honored, whether the ceiling cut it, on which
    /// attempt and host. Presence only — this logs the decision
    /// `fetch_inner` already made; it changes no wait.
    ///
    /// `requested_ms`/`honored_ms` are `Option`s on purpose: an absent or
    /// unparsable header (or a non-429 retry, where nothing was parsed)
    /// instructs nothing, and the record says so by omission — the corpus
    /// question "what fraction carry Retry-After" is answered by counting
    /// presences, which a defaulted 0 would corrupt.
    pub(super) fn log_retry(
        &self,
        url: &url::Url,
        attempt: u32,
        status: u16,
        delay_ms: u64,
        parsed: Option<&ParsedRetryAfter>,
    ) {
        warn!(
            url = %url,
            host = url.host_str().unwrap_or_default(),
            attempt = attempt,
            max_retries = self.max_retries,
            status = status,
            delay_ms = delay_ms,
            requested_ms = parsed.and_then(|reading| reading.requested_ms),
            honored_ms = parsed.map(|reading| reading.honored_ms),
            clamped = parsed.is_some_and(|reading| {
                reading
                    .requested_ms
                    .is_some_and(|requested| requested > reading.honored_ms)
            }),
            "retrying after HTTP status"
        );
    }

    /// The per-attempt conclusion (#3313 phase 1), joined to the retry
    /// records above by the shared trace: `success` when a 2xx response was
    /// received (before the body read — a body failure is a fetch error,
    /// not an attempt outcome), `terminal` for a non-retriable status,
    /// `retries_exhausted` when the ladder ends without recovery.
    pub(super) fn log_attempt_outcome(
        &self,
        url: &url::Url,
        attempt: u32,
        status: u16,
        outcome: &'static str,
    ) {
        info!(
            url = %url,
            host = url.host_str().unwrap_or_default(),
            attempt = attempt,
            status = status,
            outcome = outcome,
            "attempt outcome"
        );
    }

    /// The wait this ladder schedules before the next attempt, in milliseconds
    /// (#3293 extraction: the ONE place the decision is made).
    ///
    /// `fetch_inner` used to compute this inline. Split out so the decision is
    /// observable without sleeping: the deterministic worst-case test drives
    /// this exact function per attempt and compares the sum against
    /// [`RetryBudget::ladder_ceiling`].
    ///
    /// A `429` waits `max(Retry-After, backoff)` (BUG 6, #675: never faster
    /// than the server asked, never slower than our own ladder); every other
    /// status — 5xx and transport failures — uses the exponential step alone.
    /// `retry_after_ms` is already clamped by
    /// [`super::cookies::parse_retry_after_ms`].
    pub(super) fn status_retry_delay_ms(&self, attempt: u32, retry_after_ms: Option<u64>) -> u64 {
        std::cmp::max(retry_after_ms.unwrap_or(0), self.backoff_delay_ms(attempt))
    }

    /// Calculate the exponential backoff delay for a given attempt, capped at
    /// `backoff_max_ms`.
    ///
    /// The arithmetic is [`RetryBudget::backoff_delay_ms`]'s — not restated
    /// here — so the delay this ladder sleeps and the sum the engine's bound
    /// adds up cannot disagree.
    pub(super) fn backoff_delay_ms(&self, attempt: u32) -> u64 {
        self.retry_budget().backoff_delay_ms(attempt)
    }

    /// Sleep before the next attempt — skipped on the final one, where the
    /// loop is about to exit and the delay would only add dead latency.
    ///
    /// The run's cancellation token (T7A, #3140) cuts the wait short: without
    /// it a SIGINT landing inside a 429/5xx backoff was observed and ignored,
    /// and the ladder kept its full budget after the operator asked to stop.
    pub(crate) async fn sleep_before_retry(&self, attempt: u32, delay_ms: u64) -> BackoffWait {
        if attempt >= self.max_retries {
            return BackoffWait::Elapsed;
        }
        self.wait_ms(delay_ms).await
    }

    /// Sleep exactly `ms` — the ONE place this ladder waits, and (in tests) also
    /// the one place it RECORDS the wait.
    ///
    /// Recording here, and sleeping the same `ms` here, is the whole point
    /// (#3293 review): a recorder at the call site measured the value the CALLER
    /// passed, so a mutation between the record and the sleep — `sleep(ms + 25)`
    /// inside this function — left the record correct and escaped. With record
    /// and sleep in one function there is no "between": the number logged is the
    /// number slept, and the only remaining mutation surface is this argument,
    /// which the arrival time of the next request bounds from below.
    ///
    /// The run's cancellation token cuts the wait short (T7A, #3140). `into_inner`
    /// is the repo's poison rule — a poisoned log is a test bug, not a reason to
    /// skip the record — and the whole block is compiled out of production builds.
    pub(super) async fn wait_ms(&self, ms: u64) -> BackoffWait {
        #[cfg(test)]
        {
            let mut log = self
                .observed_waits_ms
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            log.push(ms);
        }
        match &self.cancel {
            None => {
                tokio::time::sleep(Duration::from_millis(ms)).await;
                BackoffWait::Elapsed
            },
            Some(cancel) => {
                tokio::select! {
                    () = tokio::time::sleep(Duration::from_millis(ms)) => BackoffWait::Elapsed,
                    () = cancel.cancelled() => BackoffWait::Cancelled,
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// A downloader whose token never fires waits the full delay: the
    /// historical behaviour, byte for byte.
    #[tokio::test]
    async fn uncancelled_wait_elapses() {
        let dl = WreqDownloader::from_client(new_test_client(), 5, 5);
        let started = std::time::Instant::now();
        assert_eq!(
            dl.sleep_before_retry(0, 40).await,
            BackoffWait::Elapsed,
            "no token: the wait must elapse"
        );
        assert!(started.elapsed() >= Duration::from_millis(40));
    }

    /// A fired token cuts the wait immediately instead of letting the ladder
    /// keep its budget after the operator asked to stop.
    #[tokio::test]
    async fn fired_token_cuts_the_wait() {
        let dl = WreqDownloader::from_client(new_test_client(), 5, 5);
        let cancel = CancellationToken::new();
        let dl = dl.with_cancel_token(cancel.clone());
        cancel.cancel();
        let started = std::time::Instant::now();
        assert_eq!(
            dl.sleep_before_retry(0, 40_000).await,
            BackoffWait::Cancelled,
            "a fired token must cut the backoff instead of sleeping 40 s"
        );
        assert!(started.elapsed() < Duration::from_millis(5_000));
    }

    /// The final attempt never waits: the loop is about to exit and the delay
    /// would only add dead latency.
    #[tokio::test]
    async fn final_attempt_skips_the_wait() {
        let dl = WreqDownloader::from_client(new_test_client(), 5, 5);
        let cancel = CancellationToken::new();
        let dl = dl.with_cancel_token(cancel.clone());
        assert_eq!(
            dl.sleep_before_retry(3, 40).await,
            BackoffWait::Elapsed,
            "attempt == max_retries must skip the wait even with a live token"
        );
        cancel.cancel();
    }

    /// Minimal client for the wait-policy unit tests: the client is never
    /// dialled here, only held.
    fn new_test_client() -> wreq::Client {
        wreq::Client::builder().build().expect("test client")
    }
}
