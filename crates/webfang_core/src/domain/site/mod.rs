//! Site configuration
//!
//! Configuration and builder for crawling a specific site.

mod crawler_config;

use std::time::Duration;

/// Re-exported for the intra-crate sitemap boundary (#1190): the live
/// discovery path resolves [`SitemapConfig`] from the config instead of
/// reading the raw `use_sitemap` + `sitemap_url` pair.
pub(crate) use crawler_config::SitemapConfig;
pub use crawler_config::{CrawlerConfig, CrawlerConfigBuilder};

/// Attempts a page may issue BEYOND its `1 + max_retries` ladder: the single
/// 403 UA-rotation request (#3293 review finding).
///
/// `WreqDownloader::fetch_inner` sends ONE extra request when the first attempt
/// answers `403` and the User-Agent is not pinned (`attempt == 0 &&
/// pinned_ua.is_none()`), and that request CONSUMES the attempt instead of
/// `continue`-ing the loop — so a page issues 5 requests on a 3-retry budget,
/// not 4. The bound charges for it unconditionally: a bound is a worst case, and
/// whether the rotation is available is an operator setting
/// (`--user-agent` disables it), never something the engine may assume away.
const UA_ROTATION_ATTEMPTS: u32 = 1;

/// Ceiling for a server-requested `Retry-After` on the scraping stack, in
/// milliseconds (#3293).
///
/// ONE absolute number for the two ladders that can sleep a server-dictated
/// delay: `WreqDownloader::fetch_inner` (pages and assets) and the hardened
/// scrape client's `retry_with_backoff`. A `429`'s header is a hint, never a
/// mandate — the same ceiling shape the AI stack already uses
/// (`LLM_RETRY_AFTER_MAX_MS` 30 s, `RETRY_AFTER_MAX_MS` 60 s).
///
/// # Two ceilings, deliberately, not one concept twice
///
/// This is **not** a restatement of `HttpClientConfig::backoff_max_ms`. That
/// knob governs OUR OWN exponential doubling; this constant is an absolute cap
/// on a STRANGER'S instruction, and a bound the crawl engine may rely on
/// whatever the operator typed. On the PAGE ladder they compose as
/// `min(backoff_max_ms, RETRY_AFTER_CEILING_MS)`
/// (`RetryBudget::retry_after_ceiling_ms`, the one implementation the
/// downloader and the bound both read): there the operator may TIGHTEN the cap,
/// never widen it. An operator who raises `--backoff-max-ms` to 60 s gets a
/// longer exponential ladder and a `Retry-After` still cut at 10 s, because the
/// knob is about our own doubling, not about how long a stranger may park us.
///
/// # What the two ladders actually honour (measured, #3293)
///
/// The composition is NOT symmetric, and this doc states the measured shape
/// instead of promising one rule to both ladders. The page ladder reads
/// `min(backoff_max_ms, RETRY_AFTER_CEILING_MS)`
/// (`RetryBudget::retry_after_ceiling_ms`); the hardened client's
/// `application::http_client::retry::compute_backoff_delay` cuts at THIS
/// CONSTANT alone — `secs.saturating_mul(1_000).min(RETRY_AFTER_CEILING_MS)` —
/// and never reads `backoff_max_ms`. So with `--backoff-max-ms 500` the page
/// ladder honours a header at 0.5 s while the hardened client still sleeps up
/// to 10 s. That is not a regression (before #3293 the client's branch was
/// unbounded), but it is what ships: this constant is the absolute ceiling for
/// BOTH ladders, and the `min(backoff_max_ms, …)` tightening is what
/// `RetryBudget` enforces on the page ladder only.
///
/// # A ceiling on harm, not a policy (this shape is PROVISIONAL)
///
/// The clamp is a SAFETY BOUND: an untrusted or broken `Retry-After` must never
/// sleep a run unbounded — the #1956 class, closed for the embedding adapter
/// and left open here until #3293. It is not a claim about what such a server
/// deserves.
///
/// `clamp-and-retry` — honour the cut delay, then retry — is what this tree
/// ships, and it is provisional: the policy the code already implied, stated
/// and bounded. It is NOT a decision that honouring beats marking the page
/// rate-limited or deferring the URL to an end-of-crawl queue (the only shape
/// that preserves coverage); picking among the three is #3313, and it needs
/// measurement this repository does not have: counters for
/// `retry_after_requested_ms`, `honored_ms`, `clamped` and the retry outcome over
/// a real corpus. Until those exist the clamp bounds the harm and the policy
/// question stays open on purpose.
///
/// 10 s is the page ladder's own production cap — but that cap had no policy
/// behind it: there is **no dedicated `Retry-After` knob** on the page path,
/// `backoff_max_ms` was REUSED for it, an exponential knob doubling as a header
/// policy, so `--backoff-max-ms 60000` silently reopened the unbounded-sleep
/// hole. Keeping today's value here changes no wait while giving the header a
/// ceiling that does not move with an unrelated setting. Both the ladder's sleep
/// and `RetryBudget::ladder_ceiling` read this value, so the wait a page may
/// sleep and the bound that tolerates it cannot be two different numbers.
///
/// The hardened client's single-fetch worst case is a named formula over this
/// ceiling — [`single_fetch_worst_case_secs`], which the MCP one-fetch budget
/// derives from (#3309) — so the deadline and the ladder it tolerates cannot
/// drift into equality unnoticed.
pub const RETRY_AFTER_CEILING_MS: u64 = 10_000;

/// The wall clock ONE fetch through the hardened client may legitimately
/// spend (#3309), in seconds: the initial send plus `max_retries` retries,
/// each send bounded by `timeout_secs`, each retry sleep bounded by the
/// larger of [`RETRY_AFTER_CEILING_MS`] and the exponential cap
/// `backoff_max_ms` (the Retry-After path sleeps at most the ceiling; the
/// exponential path sleeps at most the cap).
///
/// This is the retry ladder's bound — the shape #3271 used for the crawl
/// bound — named once so the MCP one-fetch budget can derive from it instead
/// of asserting a number next to it: raising a default on either side alone
/// fails the pinning test. It does not claim the UA-rotation cycles
/// `HttpClient::get_inner` can chain on repeated 403s; those are a separate,
/// pre-existing compounding outside this formula.
#[must_use]
pub const fn single_fetch_worst_case_secs(
    max_retries: u32,
    timeout_secs: u64,
    backoff_max_ms: u64,
) -> u64 {
    let worst_delay_ms = if RETRY_AFTER_CEILING_MS > backoff_max_ms {
        RETRY_AFTER_CEILING_MS
    } else {
        backoff_max_ms
    };
    let worst_ms = (1 + max_retries as u64)
        .saturating_mul(timeout_secs.saturating_mul(1000))
        .saturating_add((max_retries as u64).saturating_mul(worst_delay_ms));
    // A bound, rounded up: a sub-second remainder is still time the ladder
    // may spend, and truncating it would understate the worst case.
    worst_ms.saturating_add(999) / 1000
}

/// The retry ladder ONE page may legitimately run, and the wall clock that
/// covers it (#3266).
///
/// ONE source of truth for the three knobs the fetch ladder is built from and
/// for the arithmetic that turns them into a duration: the downloader sleeps
/// exactly [`Self::backoff_delay_ms`] between attempts, and the crawl engine
/// bounds a worker with exactly [`Self::ladder_ceiling`] — so the budget a page
/// SPENDS and the budget it is MEASURED AGAINST cannot drift apart. Before this
/// type the engine derived its bound from unrelated constants (a
/// `FETCH_TIMEOUT_PHASES` doubling plus a flat grace) that never saw the ladder
/// at all, and landed 57 s short of a 127 s ladder at production defaults —
/// failing a slow page that went on to succeed as `crawl stalled` (#3266).
///
/// Lives here rather than in `crawler_config.rs`, its natural neighbour, because
/// that file sits at its file-size ratchet (`scripts/quality-baselines.json`)
/// and may not grow by a single line; this module is the same `domain::site`
/// boundary, and the type describes a configuration knob of that boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RetryBudget {
    /// Retries AFTER the first attempt: the ladder runs `1 + max_retries`
    /// attempts in total.
    pub(crate) max_retries: u32,
    /// First backoff delay in milliseconds; every further retry doubles it.
    pub(crate) backoff_base_ms: u64,
    /// Ceiling for a single backoff delay, in milliseconds.
    pub(crate) backoff_max_ms: u64,
    /// The wait a page pays behind ANOTHER worker's per-host `not_before`.
    ///
    /// `ZERO` today because no shared per-host wait exists — and it is a named
    /// TERM, not a comment, so the day #3312 adds that gate the compiler makes
    /// its author set this field instead of remembering it. A shared wait that
    /// is not added here under-counts every page that queues behind a peer.
    pub(crate) per_host_wait: Duration,
}

impl RetryBudget {
    /// Build the budget from a run's three knobs, with no shared per-host wait
    /// (none exists yet — see [`Self::with_per_host_wait`]).
    #[must_use]
    pub(crate) const fn new(max_retries: u32, backoff_base_ms: u64, backoff_max_ms: u64) -> Self {
        Self {
            max_retries,
            backoff_base_ms,
            backoff_max_ms,
            per_host_wait: Duration::ZERO,
        }
    }

    /// Add the shared per-host wait this page pays (#3312).
    ///
    /// Not called in this tree on purpose: the gate it measures does not exist
    /// yet. It exists so the term cannot be forgotten when it does — the bound
    /// already carries the slot, and this is the only way to fill it.
    #[must_use]
    pub(crate) const fn with_per_host_wait(mut self, per_host_wait: Duration) -> Self {
        self.per_host_wait = per_host_wait;
        self
    }

    /// The exponential backoff delay before retry `attempt` (0-based), capped
    /// at [`Self::backoff_max_ms`].
    ///
    /// The single implementation of the rule: `WreqDownloader` sleeps this
    /// delay before its next attempt, and [`Self::worst_case_wait_ms`] takes it
    /// as the floor of the wait a retry may sleep.
    #[must_use]
    pub(crate) fn backoff_delay_ms(&self, attempt: u32) -> u64 {
        self.backoff_base_ms
            .saturating_mul(2_u64.saturating_pow(attempt))
            .min(self.backoff_max_ms)
    }

    /// The ceiling a server-requested `Retry-After` is cut to on this ladder
    /// (#3293): [`RETRY_AFTER_CEILING_MS`], never above the operator's own
    /// exponential cap. Both numbers are ceilings of a *wait*, so the smaller
    /// one binds — the operator may tighten this cap, never widen it. The one
    /// implementation of the composition; `WreqDownloader` delegates here.
    #[must_use]
    pub(crate) fn retry_after_ceiling_ms(&self) -> u64 {
        self.backoff_max_ms.min(RETRY_AFTER_CEILING_MS)
    }

    /// The longest ONE retry may wait: the exponential step, or a
    /// server-dictated `Retry-After` cut at [`Self::retry_after_ceiling_ms`],
    /// whichever is longer. `WreqDownloader::fetch_inner` sleeps exactly
    /// `max(Retry-After, backoff_delay_ms(attempt))`, and that header is capped
    /// before it is slept, so this is the true upper bound of the wait.
    #[must_use]
    pub(crate) fn worst_case_wait_ms(&self, attempt: u32) -> u64 {
        self.backoff_delay_ms(attempt)
            .max(self.retry_after_ceiling_ms())
    }

    /// Every wait the ladder may sleep, each at its worst, added up.
    ///
    /// The waits are attempts `0..max_retries`: the final attempt never sleeps
    /// (`WreqDownloader::sleep_before_retry` short-circuits on it, and the WARN
    /// that announces a retry is confined to attempts that actually retry).
    #[must_use]
    pub(crate) fn worst_case_wait_sum_ms(&self) -> u64 {
        (0..self.max_retries).fold(0_u64, |sum, attempt| {
            sum.saturating_add(self.worst_case_wait_ms(attempt))
        })
    }

    /// The longest wall clock ONE page's ladder may occupy, for ONE fetch.
    ///
    /// The sum of what the fetch path can actually charge, each term named:
    ///
    /// - `1 + max_retries` attempts, each capped by `fetch_ceiling` — the
    ///   client's TOTAL request timeout, with `.connect_timeout()` nested INSIDE
    ///   it (a sub-limit, never an addend);
    /// - [`UA_ROTATION_ATTEMPTS`] extra attempts: the 403 UA-rotation request,
    ///   which consumes attempt `0` without `continue`-ing the loop, so a page
    ///   on a 3-retry budget can issue 5 requests (#3293 review finding);
    /// - [`Self::worst_case_wait_sum_ms`] between the attempts;
    /// - [`Self::per_host_wait`], the shared per-host wait (zero today, #3312).
    ///
    /// # What this does NOT cover
    ///
    /// This is a WALL-CLOCK ceiling for one page in one run — not a request
    /// budget, and not a global cap on what a URL may cost. Three exclusions,
    /// named so nobody reads the number as more than it is:
    ///
    /// - **Cross-run re-drive (#3314).** There is no cap: a transiently failed
    ///   page is re-driven on every `--resume`, and `CrawlCheckpoint` carries no
    ///   attempt counter (`RawRecord.attempts` exists but is documented as not
    ///   actuated). Inside a run the scheduler never re-queues a failed URL, so
    ///   the per-URL request count there IS the ladder below.
    /// - **Redirect dials (#3315).** Every request re-follows the redirect
    ///   chain up to `MAX_REDIRECT_HOPS` (10) hops, and every retry re-sends
    ///   the GET: at production defaults one URL can emit **55 dials** in a
    ///   run (5 requests × 11 dials — `one_page_can_dial_55_times…` in the
    ///   tests below pins the arithmetic). Time-wise they are covered (the
    ///   chain lives INSIDE the per-request total timeout); dials are not
    ///   charged here, because this is a time bound — but each hop is
    ///   observable (`redirect_hop` structured event in the redirect policy),
    ///   so a trace can count them.
    /// - **The MCP one-fetch budget (#3309).** Derived from
    ///   [`single_fetch_worst_case_secs`] plus margin (180 s at defaults), so
    ///   the deadline stays behind the ladder it tolerates.
    ///
    /// # Why this reads a Retry-After ceiling and not just the backoff ladder
    ///
    /// This bound was ALREADY short before #3293, and the gap was not an
    /// oversight of the header: the page ladder has never slept only
    /// `backoff_delay_ms` — a `429` sleeps
    /// `max(min(Retry-After, cap), backoff_delay_ms)`, so an answer of
    /// `Retry-After: 8` already made one wait 8 s where the old sum counted 1 s.
    /// A 429-heavy page could outlive its own bound at production defaults, i.e.
    /// inside its legitimate budget, and be reported as `crawl stalled`.
    ///
    /// #3293 did not create that gap: it gave the header a ceiling
    /// ([`RETRY_AFTER_CEILING_MS`]), which is what turns "however long the
    /// server asked for" into a computable number. The bound now reads that
    /// number — [`Self::worst_case_wait_ms`], the larger of the two ceilings per
    /// retry — instead of the exponential half alone, and it charges the
    /// rotation attempt, so the budget a page spends and the budget the engine
    /// measures it against are one rule again.
    #[must_use]
    pub(crate) fn ladder_ceiling(&self, fetch_ceiling: Duration) -> Duration {
        fetch_ceiling
            .saturating_mul(self.max_retries.saturating_add(1 + UA_ROTATION_ATTEMPTS))
            .saturating_add(Duration::from_millis(self.worst_case_wait_sum_ms()))
            .saturating_add(self.per_host_wait)
    }
}

impl Default for RetryBudget {
    /// The domain's own fetch defaults, read from [`HttpClientConfig`] instead
    /// of restated here: 3 retries over a 1 s doubling capped at 10 s, i.e.
    /// waits of 1 + 2 + 4 s.
    fn default() -> Self {
        let http = crate::domain::HttpClientConfig::default();
        Self::new(http.max_retries, http.backoff_base_ms, http.backoff_max_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_from_the_base_until_the_cap() {
        let budget = RetryBudget::new(5, 1_000, 3_000);

        assert_eq!(budget.backoff_delay_ms(0), 1_000);
        assert_eq!(budget.backoff_delay_ms(1), 2_000);
        assert_eq!(
            budget.backoff_delay_ms(2),
            3_000,
            "the third doubling (4 s) is capped at backoff_max_ms"
        );
        assert_eq!(
            budget.backoff_delay_ms(u32::MAX),
            3_000,
            "an absurd attempt saturates instead of overflowing"
        );
    }

    #[test]
    fn the_sum_counts_only_the_waits_the_ladder_actually_sleeps() {
        let production = RetryBudget::default();

        assert_eq!(production.max_retries, 3);
        assert_eq!(
            production.worst_case_wait_sum_ms(),
            30_000,
            "3 retries, each at the 10 s scraping ceiling; the 4th attempt never waits"
        );

        let no_retries = RetryBudget::new(0, 1_000, 10_000);
        assert_eq!(
            no_retries.worst_case_wait_sum_ms(),
            0,
            "a ladder with no retry sleeps nothing"
        );
    }

    #[test]
    fn the_ceiling_covers_every_attempt_plus_every_wait() {
        // The production shape: 5 requests (4 attempts + the 403 rotation)
        // x 30 s, and 3 waits a 429 can force to the 10 s ceiling each.
        assert_eq!(
            RetryBudget::default().ladder_ceiling(Duration::from_secs(30)),
            Duration::from_secs(180),
            "the ladder ceiling is what the engine's no-progress bound must cover"
        );
        // The same ladder at the stall fixture's 1 s attempt ceiling.
        assert_eq!(
            RetryBudget::default().ladder_ceiling(Duration::from_secs(1)),
            Duration::from_secs(35)
        );
    }

    /// #3315: one page can dial 55 times at production defaults — 5 requests
    /// (initial + 3 retries + the 403 rotation) × 11 dials (1 + 10 redirect
    /// hops). The time bound never sees this number; pinning the arithmetic
    /// from the budget's own knobs and the named hop limit is what stops it
    /// being folklore. The limit value itself is unchanged (S4).
    #[test]
    fn one_page_can_dial_55_times_at_production_defaults() {
        use crate::domain::ssrf_guard::MAX_REDIRECT_HOPS;

        let budget = RetryBudget::default();
        assert_eq!(
            budget.max_retries, 3,
            "the production retry count the ladder charges"
        );
        assert_eq!(
            MAX_REDIRECT_HOPS, 10,
            "the redirect limit itself is unchanged (#3315 S4)"
        );
        let requests = 1 + budget.max_retries + UA_ROTATION_ATTEMPTS;
        assert_eq!(requests, 5, "4 attempts + the rotation request");
        assert_eq!(
            requests * (1 + u32::try_from(MAX_REDIRECT_HOPS).expect("10 fits u32")),
            55,
            "5 requests x 11 dials: the dial bound the ladder doc states"
        );
    }

    #[test]
    fn the_operator_may_tighten_the_retry_after_cap_but_never_widen_it() {
        // The composition (#3293), the sentence an operator reads in the doc: the
        // knob governs our own exponential ladder, the ceiling caps a stranger's
        // instruction, and the smaller one binds.
        let tightened = RetryBudget::new(3, 1_000, 5_000);
        assert_eq!(
            tightened.retry_after_ceiling_ms(),
            5_000,
            "a --backoff-max-ms BELOW the ceiling narrows the honored Retry-After too"
        );

        let widened = RetryBudget::new(3, 1_000, 60_000);
        assert_eq!(
            widened.retry_after_ceiling_ms(),
            RETRY_AFTER_CEILING_MS,
            "a --backoff-max-ms ABOVE the ceiling lengthens the exponential ladder and \
             leaves the Retry-After cap where it was"
        );
        // A longer ladder still reaches its own 60 s exponential cap, which is
        // why the bound reads the MAX of the two ceilings per retry.
        assert_eq!(
            RetryBudget::new(8, 1_000, 60_000).worst_case_wait_ms(7),
            60_000,
            "the exponential half is bounded by backoff_max_ms, not by the Retry-After ceiling"
        );
    }

    /// Condition C of the #3293 review: the shared per-host wait is a NAMED term
    /// of the bound, not a comment. Zero today (#3312 will add the gate), and it
    /// moves the bound the moment someone fills it — which is the point: a term
    /// cannot be forgotten the way a sentence can.
    #[test]
    fn the_shared_per_host_wait_is_a_term_of_the_bound() {
        let production = RetryBudget::default();
        let fetch = Duration::from_secs(30);

        assert_eq!(
            production.per_host_wait,
            Duration::ZERO,
            "no shared per-host wait exists yet (#3312)"
        );
        let with_gate = production.with_per_host_wait(Duration::from_secs(45));
        assert_eq!(
            with_gate.ladder_ceiling(fetch),
            production
                .ladder_ceiling(fetch)
                .saturating_add(Duration::from_secs(45)),
            "a page that waits behind a peer's not_before pays that wait ON TOP of its ladder"
        );
    }

    /// S3 (#3293): the bound and the ladder are ONE number, compared here rather
    /// than in a comment.
    ///
    /// The worst case is computed independently of the implementation — one
    /// fetch ceiling per attempt, plus one server-dictated wait per retry, each
    /// cut at the scraping ceiling. Moving either side alone breaks the
    /// equality: raising `RETRY_AFTER_CEILING_MS` without counting it fails
    /// here, and counting a wait the downloader cannot sleep (e.g. reverting to
    /// the exponential sum, which is 23 s smaller at production defaults) fails
    /// too.
    #[test]
    fn the_bound_equals_the_worst_case_a_429_heavy_page_may_spend() {
        let production = RetryBudget::default();
        let fetch = Duration::from_secs(30);
        // Derived from the PROTOCOL, not from the formula under test: a page
        // issues at most 5 requests (4 attempts + the 403 rotation), and pays at
        // most 3 waits, each no longer than the header's ceiling.
        let worst_case = fetch
            .saturating_mul(5)
            .saturating_add(Duration::from_millis(RETRY_AFTER_CEILING_MS).saturating_mul(3));

        assert_eq!(
            production.ladder_ceiling(fetch),
            worst_case,
            "the bound must be the worst case a page may SPEND: {worst_case:?} \
             (5 requests x 30 s + 3 x a 10 s Retry-After); anything else is a bound \
             that lies about the ladder it measures"
        );
        // What the old formula said, and the two gaps this closes: 4 x 30 s +
        // (1 + 2 + 4) s = 127 s — 23 s of honoured Retry-After plus the 30 s the
        // 403 rotation request was never charged. Pinned so a revert has to name
        // the 53 s it puts back.
        let old_formula = Duration::from_secs(120).saturating_add(Duration::from_secs(7));
        assert_eq!(
            production.ladder_ceiling(fetch).saturating_sub(old_formula),
            Duration::from_secs(53),
            "23 s (Retry-After allowance) + 30 s (403 rotation request)"
        );
    }

    /// #3309: the hardened single-fetch ladder's worst case counts every
    /// send and every sleep at its bound — initial send plus retries, each
    /// sleep at the larger of the Retry-After ceiling and the exponential cap.
    #[test]
    fn single_fetch_worst_case_counts_every_send_and_sleep() {
        // Production defaults + Retry-After at the clamp: 4 sends x 30 s
        // plus 3 sleeps x 10 s.
        assert_eq!(single_fetch_worst_case_secs(3, 30, 10_000), 150);
        // An exponential cap raised above the ceiling binds instead.
        assert_eq!(single_fetch_worst_case_secs(3, 30, 60_000), 300);
        // No retries: one send, no sleeps.
        assert_eq!(single_fetch_worst_case_secs(0, 30, 10_000), 30);
    }
}
