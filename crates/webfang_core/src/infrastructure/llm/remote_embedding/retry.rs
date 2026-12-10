use std::time::Duration;

use jiff::Timestamp;

use super::{BACKOFF_BASE_MS, BACKOFF_MAX_MS, RETRY_AFTER_MAX_MS};
use crate::infrastructure::retry_after::{parse_retry_after, ParsedRetryAfter};

/// Retry delay in milliseconds before attempt `attempt` (1-based): the max
/// of `Retry-After` and exponential backoff from the 1s base (capped at
/// 10s), mirroring the hardened HTTP client convention.
///
/// Pure so the policy is unit-testable without sleeping. A
/// [`Duration::ZERO`] `Retry-After` (past HTTP-date, or an explicit `0`)
/// carries no instruction, so the exponential floor stands alone.
///
/// Total by construction: the result is at most
/// [`RETRY_AFTER_MAX_MS`], because a `retry_after` argument is expected to be
/// pre-clamped by [`retry_after_delay`] and is clamped again here. The second
/// clamp is dead code for every current caller, and that is the point — this
/// function is the last thing standing between a hostile header and a
/// `tokio::time::sleep`, so its fallback must be bounded even if a future
/// caller forgets to bound its input. `u64::MAX` milliseconds would be ~584M
/// years of sleep, i.e. an indefinite hang that looks like a stuck process.
pub(super) fn backoff_delay_ms(attempt: u32, retry_after: Option<Duration>) -> u64 {
    let exponential = BACKOFF_BASE_MS
        .saturating_mul(2u64.pow(attempt.saturating_sub(1)))
        .min(BACKOFF_MAX_MS);
    match retry_after {
        Some(delay) if !delay.is_zero() => exponential.max(
            u64::try_from(delay.as_millis())
                .unwrap_or(u64::MAX)
                .min(RETRY_AFTER_MAX_MS),
        ),
        _ => exponential,
    }
}

/// Clamp one requested `Retry-After` delay to [`RETRY_AFTER_MAX_MS`].
///
/// The clamp is **not** silent: an oversized instruction is a server asking
/// for more than the adapter will ever grant, which an operator triaging a
/// stall needs to see. Only a request strictly above the ceiling warns — an
/// absent, empty, unparsable, `"0"` or past-date header carries no oversized
/// instruction and reaches here untouched.
fn clamp_retry_after(requested: Duration, raw: &str) -> Duration {
    let ceiling = Duration::from_millis(RETRY_AFTER_MAX_MS);
    if requested <= ceiling {
        return requested;
    }
    tracing::warn!(
        raw = %raw,
        // `as_millis` is a u128; saturate rather than truncate a hostile value.
        requested_ms = u64::try_from(requested.as_millis()).unwrap_or(u64::MAX),
        honored_ms = RETRY_AFTER_MAX_MS,
        "remote embedding Retry-After exceeds the honored ceiling; clamped"
    );
    ceiling
}

/// `Retry-After` header value → the delay the server asked for, in either
/// wire form RFC 9110 §10.2.3 allows.
///
/// Both forms are honored: `delay-seconds` (`"120"`) and `HTTP-date`
/// (`"Sun, 06 Nov 1994 08:49:37 GMT"`) — each bounded by
/// [`RETRY_AFTER_MAX_MS`], as described below.
///
/// Classification is the shared parser's
/// ([`crate::infrastructure::retry_after::parse_retry_after`], #3311): the
/// zone gate, the obsolete-form refusals and the wide-epoch date handling
/// live there and in its `http_date` submodule, in exactly one place. This
/// function only maps the verdict onto this stack's outcomes, which are
/// unchanged by the extraction — including `Overflow`, which answers
/// [`None`] here exactly as the fall-through it replaces did.
///
/// `now` is a **parameter**, not a `Utc::now()` call inside: that is what
/// makes the HTTP-date branch assertable with exact values from the in-crate
/// test module — no clock mock, no sleeping. The conversion is pure, so it
/// does not belong on the public surface; what the crate's users observe is
/// the retry behavior, pinned through the public port.
///
/// [`None`] when the header is absent, empty, or parses in neither form;
/// the caller then falls back to exponential backoff (and says so in a
/// `warn!` — the discard is never silent).
///
/// A date at or before `now` yields [`Duration::ZERO`] ("retry now"),
/// clamped explicitly: a stale date must never become a negative
/// duration. An explicit `"0"` yields the same `ZERO`, whose `is_zero` arm
/// in the caller stands the exponential floor back up.
///
/// Any honored delay is clamped to [`RETRY_AFTER_MAX_MS`] here, not at the
/// call site, so both wire forms and the unit tests share one bound.
///
/// # Observability
///
/// The oversized case warns **from inside this function**
/// ([`clamp_retry_after`]) rather than being handed back for the caller to
/// warn about. Two reasons, both about this function's signature: it returns
/// a bare `Option<Duration>`, so a clamp is only detectable here *before* the
/// requested magnitude is discarded — afterwards `RETRY_AFTER_MAX_MS` is
/// indistinguishable from a legitimate `Retry-After: 60`, and a caller-side
/// comparison would double-warn on every honest header that happens to sit on
/// the boundary. The call site keeps its own `warn!` for the case this one
/// cannot cover (unparsable → `None`), carrying the `provider_id`; this
/// warning carries the raw value and both magnitudes, which is what identifies
/// the hostile header in a trace.
pub(super) fn retry_after_delay<A: Into<Timestamp>>(
    header: Option<&str>,
    now: A,
) -> Option<Duration> {
    let now: Timestamp = now.into();
    let raw = header.map_or("", str::trim);
    match parse_retry_after(header, now) {
        ParsedRetryAfter::DeltaSecs(secs) => {
            Some(clamp_retry_after(Duration::from_secs(secs), raw))
        },
        ParsedRetryAfter::FutureDate(delay) => Some(clamp_retry_after(delay, raw)),
        ParsedRetryAfter::PastDate => Some(Duration::ZERO),
        // Absent, empty and unparsable answer the `None` they always have on
        // this stack (exponential backoff behind the call site's warn), and
        // `Overflow` answers it too — the verdict of the fall-through this
        // match replaces, where digits beyond `u64` parsed in neither form.
        ParsedRetryAfter::Absent
        | ParsedRetryAfter::Empty
        | ParsedRetryAfter::Overflow
        | ParsedRetryAfter::Unparsable => None,
    }
}

/// The `chrono` names the frozen `retry_tests.rs` still writes, over `jiff`:
/// ODD S4 pins that file's bytes, so the code side carries the compatibility.
#[cfg(test)]
#[path = "retry_chrono_compat.rs"]
mod chrono_compat;
#[cfg(test)]
// Reached through `use super::*` inside `retry_tests.rs`.
#[allow(unused_imports)]
use self::chrono_compat::{DateTime, Utc};

#[cfg(test)]
#[path = "retry_tests.rs"]
mod tests;

/// Zone-grammar parity with the pre-migration `chrono` parser, pinned at the
/// `now` every measured case was taken at (`2026-01-01T00:00:00Z`).
///
/// Kept apart from the frozen `retry_tests.rs` (ODD S4 pins that file's bytes)
/// and asserted as pure values: no clock, no network, no filesystem.
#[cfg(test)]
mod zone_grammar_tests {
    use std::time::Duration;

    use jiff::Timestamp;

    use super::{backoff_delay_ms, retry_after_delay, RETRY_AFTER_MAX_MS};

    fn now_2026() -> Timestamp {
        "2026-01-01T00:00:00Z"
            .parse()
            .expect("the RFC 3339 fixture parses")
    }

    /// The regression this gate closes: `jiff` reads a zone chrono refused, so
    /// these four headers used to answer `Some` (a sleep, or a clamped one)
    /// where chrono answered `None` (the caller's exponential backoff).
    #[test]
    fn out_of_grammar_zones_degrade_to_backoff() {
        let now = now_2026();
        for raw in [
            "Sun, 06 Nov 1994 08:49:37 UTC",
            "Sun, 06 Nov 1994 08:49:37 XYZ",
            "Sat, 01 Jan 2050 00:00:00 UTC",
            "Sat, 01 Jan 2050 00:00:00 XYZ",
        ] {
            assert_eq!(retry_after_delay(Some(raw), now), None, "{raw}");
            // What the caller does with that `None`: the 1 000 ms floor, never
            // a sleep and never the honored ceiling.
            assert_eq!(
                backoff_delay_ms(1, retry_after_delay(Some(raw), now)),
                1_000,
                "{raw}"
            );
        }
    }

    /// The counterweight: every zone chrono did accept keeps the verdict it had
    /// before the migration, to the millisecond.
    #[test]
    fn chronos_zone_set_keeps_its_pre_migration_verdicts() {
        let now = now_2026();
        let ceiling = Duration::from_millis(RETRY_AFTER_MAX_MS);
        // Far future: clamped to the honored ceiling (jiff refuses the year-9999
        // date outright, so this one also pins the `epoch_second` fallback).
        assert_eq!(
            retry_after_delay(Some("Sat, 01 Jan 2050 00:00:00 GMT"), now),
            Some(ceiling)
        );
        assert_eq!(
            retry_after_delay(Some("Fri, 31 Dec 9999 23:59:59 GMT"), now),
            Some(ceiling)
        );
        // Past dates: retry now, whatever the zone spelling.
        assert_eq!(
            retry_after_delay(Some("Sun, 06 Nov 1994 08:49:37 GMT"), now),
            Some(Duration::ZERO)
        );
        assert_eq!(
            retry_after_delay(Some("Sun, 06 Nov 1994 08:49:37 EST"), now),
            Some(Duration::ZERO)
        );
        assert_eq!(
            retry_after_delay(Some("Sun, 06 Nov 1994 08:49:37 +0530"), now),
            Some(Duration::ZERO)
        );
    }

    /// RFC 9110 §10.2.3 fixes the field value at `Retry-After = HTTP-date /
    /// delay-seconds`, and §5.6.7 fixes `HTTP-date = IMF-fixdate / obs-date`
    /// with `IMF-fixdate = day-name "," SP date1 SP time-of-day SP GMT` — a
    /// single space-separated date ending in the literal `GMT`. No production
    /// rule of either grammar admits a trailing RFC 2822 comment, and
    /// `comment` (RFC 9110 §5.6.5) is not referenced by `HTTP-date`.
    ///
    /// chrono's RFC 2822 parser accepted those trailing comments by accident,
    /// so the three commented headers below used to answer `Some` — a sleep
    /// the grammar never asked for. They answer `None`, and the caller's
    /// exponential backoff stands. Documented here so the accidental
    /// permissiveness of the old parser is not mistaken for the contract.
    #[test]
    fn trailing_rfc2822_comments_are_not_an_http_date() {
        let now = now_2026();
        for raw in [
            "Sat, 01 Jan 2050 00:00:00 GMT (comment)",
            "Sat, 01 Jan 2050 00:00:00 GMT(x)",
            "Sat, 01 Jan 2050 00:00:00 GMT (a)(b)",
        ] {
            assert_eq!(retry_after_delay(Some(raw), now), None, "{raw}");
            // What the caller does with that `None`: the 1 000 ms floor, never
            // the honored ceiling, never a sleep.
            assert_eq!(
                backoff_delay_ms(1, retry_after_delay(Some(raw), now)),
                1_000,
                "{raw}"
            );
        }
    }

    /// The counterweight of the comment test: the same comments removed, the
    /// value is an IMF-fixdate again and the honored delay returns. This is
    /// what keeps the refusal above specific to the trailing comment rather
    /// than to the date itself.
    #[test]
    fn the_same_dates_without_the_comment_are_honored() {
        let now = now_2026();
        assert_eq!(
            retry_after_delay(Some("Sat, 01 Jan 2050 00:00:00 GMT"), now),
            Some(Duration::from_secs(60))
        );
        assert_eq!(
            retry_after_delay(Some("Sat, 01 Jan 2050 00:00:00 UTC"), now),
            None,
            "the zone is still chrono's set: UTC is out of grammar"
        );
    }
}
