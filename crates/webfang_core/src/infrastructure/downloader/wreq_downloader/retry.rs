//! Retry-policy arithmetic for the attempt ladder, plus the run's
//! cancellation token that cuts it (T7A, #3140).
//!
//! Extracted from `wreq_downloader.rs` to keep that grandfathered file from
//! growing: a pure move, no behaviour change.

use std::time::Duration;

use jiff::Timestamp;
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

use super::WreqDownloader;
use crate::domain::downloader_port::DownloadError;
use crate::domain::site::RetryBudget;
use crate::infrastructure::retry_after::{parse_retry_after, ParsedRetryAfter};

#[path = "retry_after_reading.rs"]
mod reading;

pub(super) use self::reading::{
    clamped_retry_after_ms, requested_ms_of, RetryAfterCase, RetryAfterReading, RetryAfterVerdict,
    RetryLogRecord,
};

/// Outcome of the pre-retry wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BackoffWait {
    /// The full delay elapsed — the next attempt runs as usual.
    Elapsed,
    /// The run's cancellation token fired first (T7A, #3140): the caller
    /// breaks the ladder and no further request is started. Since #3467 the
    /// item concludes with [`DownloadError::Cancelled`] — never the last
    /// observed status — so a wait nobody waited out can neither teach the
    /// per-host gate nor spend a transient attempt. Same semantics as a
    /// cancelled pacing wait: the wait is abandoned, the work is not begun.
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

    /// The `Retry-After` reading of a response (#3293, #3311, #3313 phase 1):
    /// the header classified by the shared parser ([`parse_retry_after`]),
    /// policy applied here. The verdict always names its case; a `reading` of
    /// `None` means the server instructed nothing this ladder can honour —
    /// the exponential step alone decides, in [`Self::status_retry_delay_ms`].
    ///
    /// Declared outcomes per form, pinned by `retry_after_3311_tests`:
    /// - absent → no reading, case `absent` (no instruction was sent);
    /// - empty / unparsable → no reading, case `empty` / `unparsable`, plus a
    ///   `debug!` carrying the raw header;
    /// - delta-seconds / future HTTP-date → the wait cut at
    ///   [`Self::retry_after_ceiling_ms`], the cut named at `debug!`;
    /// - delta-seconds overflowing `u64` → the ceiling: a valid instruction
    ///   of absurd magnitude, clamped by decision — never the shortest wait;
    /// - explicit `0` / past HTTP-date → the exponential floor plus jitter
    ///   ([`Self::zero_floor_ms`]), distinct from garbage.
    ///
    /// The case rides the verdict so the one WARN a retry emits can tell a
    /// garbage header from an absent one without DEBUG enabled; the reading
    /// carries both sides of the cut, so that WARN can also say what the
    /// server asked and what was honored. The ONE place the fetch path turns
    /// a response into a wait; split out so the clamp chain (header →
    /// honoured value → scheduled delay) is drivable without a socket budget.
    pub(super) fn retry_after_ms(
        &self,
        url: &url::Url,
        response: &wreq::Response,
        attempt: u32,
    ) -> RetryAfterVerdict {
        let ceiling_ms = self.retry_after_ceiling_ms();
        let raw = response
            .headers()
            .get("retry-after")
            .and_then(|value| value.to_str().ok());
        let parsed = parse_retry_after(raw, Timestamp::now());
        let requested_ms = requested_ms_of(parsed);
        let (case, honored_ms) = match parsed {
            ParsedRetryAfter::Absent => (RetryAfterCase::Absent, None),
            ParsedRetryAfter::Empty => {
                debug!(
                    retry_after_case = "empty",
                    "Retry-After header is empty; falling back to exponential backoff"
                );
                (RetryAfterCase::Empty, None)
            },
            ParsedRetryAfter::Unparsable => {
                debug!(
                    retry_after_case = "unparsable",
                    raw = %raw.unwrap_or_default(),
                    "Retry-After header unparsable; falling back to exponential backoff"
                );
                (RetryAfterCase::Unparsable, None)
            },
            ParsedRetryAfter::DeltaSecs(0) => {
                (RetryAfterCase::Zero, Some(self.zero_floor_ms(url, attempt)))
            },
            ParsedRetryAfter::PastDate => (
                RetryAfterCase::PastDate,
                Some(self.zero_floor_ms(url, attempt)),
            ),
            ParsedRetryAfter::DeltaSecs(_) => (
                RetryAfterCase::DeltaSeconds,
                Some(clamped_retry_after_ms(
                    requested_ms.unwrap_or(u64::MAX),
                    ceiling_ms,
                    "delta_seconds",
                )),
            ),
            ParsedRetryAfter::FutureDate(_) => (
                RetryAfterCase::HttpDate,
                Some(clamped_retry_after_ms(
                    requested_ms.unwrap_or(u64::MAX),
                    ceiling_ms,
                    "http_date",
                )),
            ),
            ParsedRetryAfter::Overflow => {
                debug!(
                    retry_after_case = "overflow",
                    requested_ms = u64::MAX,
                    honored_ms = ceiling_ms,
                    ceiling_ms = ceiling_ms,
                    "Retry-After exceeds u64 seconds; clamped to the scraping ceiling"
                );
                (RetryAfterCase::Overflow, Some(ceiling_ms))
            },
        };
        RetryAfterVerdict {
            case,
            reading: honored_ms.map(|honored_ms| RetryAfterReading {
                requested_ms,
                honored_ms,
            }),
        }
    }

    /// The `Retry-After` a finished attempt carries into the delay decision:
    /// parsed only on a `429` (the one status whose ladder the header
    /// governs), `None` on every other status. One line at each `fetch_inner`
    /// call site, so the grandfathered file does not grow (#3311 ratchet).
    pub(super) fn retry_after_for(
        &self,
        status: u16,
        url: &url::Url,
        response: &wreq::Response,
        attempt: u32,
    ) -> Option<RetryAfterVerdict> {
        (status == 429).then(|| self.retry_after_ms(url, response, attempt))
    }

    /// The wait an explicit `0` — or a past HTTP-date asking for the same
    /// instant — is floored at (#3311): the exponential step for this attempt
    /// PLUS deterministic jitter, itself cut at the declared worst single
    /// wait ([`RetryBudget::worst_case_wait_ms`]) so the #3293 bound sums
    /// exactly as declared. Never shorter than the step a polite client
    /// sleeps on garbage; never a literal "retry now".
    fn zero_floor_ms(&self, url: &url::Url, attempt: u32) -> u64 {
        let budget = self.retry_budget();
        let floor = budget.backoff_delay_ms(attempt);
        let jitter = zero_jitter_ms(url, attempt, budget.backoff_base_ms);
        floor
            .saturating_add(jitter)
            .min(budget.worst_case_wait_ms(attempt))
    }

    /// The per-retry structured record (#3313 phase 1): what the server
    /// asked, what the ladder honored, whether the ceiling cut it, on which
    /// attempt and host. Presence only — this logs the decision
    /// `fetch_inner` already made; it changes no wait.
    ///
    /// This is the ONE WARN a retry emits: the case events in
    /// [`Self::retry_after_ms`] are `debug!`, so a clamped retry reports
    /// itself once, with every field, instead of twice. `retry_after_case`
    /// keeps the reason in that WARN — `absent`, `empty`, `unparsable`,
    /// `delta_seconds`, `zero`, `past_date`, `http_date`, `overflow` — so a
    /// garbage header stays distinguishable from a missing one in production.
    ///
    /// `requested_ms`/`honored_ms` are `Option`s on purpose: an absent or
    /// unparsable header instructs nothing, and the record says so by
    /// omission — the corpus question "what fraction carry Retry-After"
    /// is answered by counting presences, which a defaulted 0 would
    /// corrupt. On 503 the header is read for the record and the gate
    /// signal only, never for the wait: the appended
    /// `delay_uses_retry_after`/`ceiling_ms` say so, and
    /// `RetryAfterLogFields` documents the exact JSONL schema (absent
    /// vs. "not read") consumers must follow.
    ///
    /// Emitted AFTER the wait: a retry that RUNS, not one scheduled — a
    /// cancellation in backoff leaves no record (and none carrying the
    /// `Retry-After` behind it); that attempt ends `cancelled` instead.
    /// `ua_rotated` marks only the rotated request of attempt 0; the
    /// rotated UA does not persist to later attempts (confounder).
    pub(super) fn log_retry(&self, url: &url::Url, attempt: u32, record: &RetryLogRecord<'_>) {
        let fields = record.fields(self.retry_after_ceiling_ms());
        warn!(
            url = %url,
            host = url.host_str().unwrap_or_default(),
            attempt = attempt,
            max_retries = self.max_retries,
            status = record.status,
            delay_ms = record.delay_ms,
            retry_after_case = fields.case,
            requested_ms = fields.requested_ms,
            honored_ms = fields.honored_ms,
            clamped = fields.clamped,
            ua_rotated = record.ua_rotated.then_some(true),
            delay_uses_retry_after = fields.delay_uses_retry_after,
            ceiling_ms = fields.ceiling_ms,
            "retrying after HTTP status"
        );
    }

    /// The per-attempt conclusion (#3313 phase 1), joined to the retry
    /// records above by the shared trace: `success` on a received 2xx
    /// (before the body read — a body failure is a fetch error, not an
    /// attempt outcome), `terminal` for a non-retriable status,
    /// `retries_exhausted` ending on a status, and PR-1a's completions so
    /// every request is classified exactly once: `transport_error`,
    /// `permanent_error`, `resolution_error`, `waf_blocked`, `cancelled`
    /// (since #3467 the returned error is [`DownloadError::Cancelled`] too,
    /// not a label over the last Http/transport error). `status` is
    /// `Option`: absent means no response (the `0` sentinel broke grouping
    /// by status). `ua_rotated`: see `log_retry`.
    pub(super) fn log_attempt_outcome(
        &self,
        url: &url::Url,
        attempt: u32,
        status: Option<u16>,
        outcome: &'static str,
        ua_rotated: bool,
    ) {
        info!(
            url = %url,
            host = url.host_str().unwrap_or_default(),
            attempt = attempt,
            status = status,
            outcome = outcome,
            ua_rotated = ua_rotated.then_some(true),
            "attempt outcome"
        );
    }

    /// The transport branch's retry record (#3313 PR-1a): the retry-class
    /// event of a request that failed in transport and WILL be retried —
    /// the counterpart of `log_retry` for the status branch. Like it, this
    /// is emitted AFTER the backoff actually elapsed: a cancelled wait
    /// emits no record and concludes as a `cancelled` outcome instead.
    /// `delay_ms` is the wait that was slept, captured by the caller so the
    /// logged number and the slept number are the same value by
    /// construction. No `status`: a transport failure received no response.
    pub(super) fn log_transport_retry(
        &self,
        url: &url::Url,
        attempt: u32,
        delay_ms: u64,
        error: &DownloadError,
    ) {
        warn!(
            url = %url,
            attempt = attempt,
            max_retries = self.max_retries,
            error = %error,
            delay_ms = delay_ms,
            "transport failure fetching URL — retrying"
        );
    }

    /// The honored `Retry-After` signal a finished attempt carries out of
    /// the ladder (#3312): read on 429 and 503 — the two statuses the
    /// per-host gate feeds on — `None` on every other status. Reading on
    /// The error a ladder that spent every attempt returns (#3312 tail):
    /// the last transport error when there is one, else an `Http` carrying
    /// the last observed status and the honored signal the gate feeds on.
    pub(super) fn exhausted_error(
        &self,
        last_error: Option<DownloadError>,
        last_status: u16,
        retry_after_ms: Option<u64>,
    ) -> DownloadError {
        last_error.unwrap_or(DownloadError::Http {
            status: last_status,
            message: format!("retries exhausted at status {last_status}"),
            retry_after_ms,
        })
    }

    /// The concluding outcome label and honest status for a ladder that
    /// ends without recovery (#3313 PR-1a): `cancelled` when the final wait
    /// was cut by the run token — and, since #3467, the returned error is
    /// the cancellation itself, so neither the gate teach nor transient
    /// accounting can spend on a wait nobody waited out (a REAL expiry
    /// still surfaces the last error via [`Self::exhausted_error`]);
    /// `transport_error` with no status when the ladder ends on a
    /// transport failure; `retries_exhausted` with the last observed
    /// status otherwise. A pure decision, split out so `fetch_inner`
    /// gains no branch.
    pub(super) fn exhausted_outcome(
        cancelled_in_backoff: bool,
        ended_in_transport: bool,
        last_status: u16,
    ) -> (&'static str, Option<u16>) {
        match (cancelled_in_backoff, ended_in_transport) {
            (true, true) => ("cancelled", None),
            (true, false) => ("cancelled", Some(last_status)),
            (false, true) => ("transport_error", None),
            (false, false) => ("retries_exhausted", Some(last_status)),
        }
    }

    /// The honored signal, the delay verdict and the logging verdict read
    /// together (#3312, #3313 PR-1b): the signal is read on 429 and 503
    /// (the statuses the per-host gate feeds on); reading it on 503
    /// changes no wait, because the delay decision still passes the
    /// honored value only on 429. The third value retains the 503 verdict
    /// for the retry record alone — the delay verdict keeps coming from
    /// `retry_after_for` untouched, so the logging verdict cannot reach
    /// the wait calculation.
    pub(super) fn retry_after_pair(
        &self,
        status: u16,
        url: &url::Url,
        response: &wreq::Response,
        attempt: u32,
    ) -> (
        Option<u64>,
        Option<RetryAfterVerdict>,
        Option<RetryAfterVerdict>,
    ) {
        let verdict = self.retry_after_for(status, url, response, attempt);
        let logging_verdict = if status == 503 {
            Some(self.retry_after_ms(url, response, attempt))
        } else {
            verdict
        };
        let signal = match verdict.as_ref().and_then(|v| v.honored_ms()) {
            Some(honored) => Some(honored),
            None if status == 503 => logging_verdict.as_ref().and_then(|v| v.honored_ms()),
            None => None,
        };
        (signal, verdict, logging_verdict)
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
    /// `retry_after_ms` is already clamped by [`Self::retry_after_ms`], so the
    /// caller passes the reading's honoured side.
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

/// Deterministic jitter in `[0, span_ms)` for the zero floor (#3311).
///
/// A pure hash of (host, path, attempt): no RNG state to seed, inject or
/// race, and the same input always waits the same jitter — which is what
/// lets the test pin the exact value (the wiremock fixture's attempt-0
/// jitter is pinned in `retry_after_3311_tests`). It spreads retries across
/// hosts, paths and attempts; two workers hitting the identical URL at the
/// identical attempt wait identically, behind the exponential floor that
/// already bounds them.
fn zero_jitter_ms(url: &url::Url, attempt: u32, span_ms: u64) -> u64 {
    if span_ms == 0 {
        return 0;
    }
    // FNV-1a over an explicit byte layout (host, 0, path, 0, attempt LE),
    // not `DefaultHasher`: `SipHash` output is an implementation detail
    // that may change between toolchain releases, which would silently
    // move the pinned jitter value (and every operator-visible wait). The
    // layout here is the contract; `retry_after_3311_tests` pins it.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut feed = |bytes: &[u8]| {
        for &byte in bytes {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100_0000_01b3);
        }
    };
    feed(url.host_str().unwrap_or_default().as_bytes());
    feed(&[0]);
    feed(url.path().as_bytes());
    feed(&[0]);
    feed(&attempt.to_le_bytes());
    hash % span_ms
}
