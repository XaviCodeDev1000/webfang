//! Shared `Retry-After` classification (RFC 9110 §10.2.3) for every HTTP
//! stack (#3311).
//!
//! One parser, classified once: the page ladder (`WreqDownloader`) and the
//! LLM stacks read the same verdict and apply their own policy (their own
//! ceiling, their own floor) to it. Before #3311 the page path carried a
//! three-line parser of its own that collapsed every non-`u64` form —
//! HTTP-date past or future, garbage, empty, `u64` overflow — into the same
//! silent 1 s, while the embeddings stack already parsed both wire forms
//! correctly. A third implementation was the defect; this module is the one
//! both stacks share.
//!
//! The parser is pure classification: it never clamps, floors or logs. What
//! an oversized instruction costs is each stack's stated policy, pinned by
//! that stack's tests (`retry_after_3311_tests` for the page ladder,
//! `remote_embedding::retry_tests` for embeddings).

mod http_date;

use std::num::IntErrorKind;
use std::time::Duration;

use jiff::Timestamp;

/// What one `Retry-After` header value asked for, classified once (#3311).
///
/// The variants are the distinguishable cases the old page parser merged
/// into a single 1 s. Stacks map them to waits; the enum itself carries no
/// policy beyond the classification facts stated per variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ParsedRetryAfter {
    /// No header was present. Carries no instruction at all.
    Absent,
    /// Present but empty once trimmed.
    Empty,
    /// `delay-seconds` form fitting in `u64` (`"0"` included — zero is a
    /// parse fact here; flooring it is the caller's policy, and the page
    /// ladder and embeddings floor it differently on purpose).
    DeltaSecs(u64),
    /// `delay-seconds` form — digits, a valid RFC 9110 instruction — that
    /// exceeds `u64`. An absurd magnitude to clamp, never garbage to ignore:
    /// it is the most hostile value a server can send, and the case the old
    /// page parser read as the shortest possible wait.
    Overflow,
    /// HTTP-date at or before `now`: the instant has already passed, so the
    /// instruction is "retry now" in the past tense.
    PastDate,
    /// HTTP-date after `now`: wait this long. Saturates at `Duration::MAX`
    /// for instants beyond `Duration`'s range — still an oversized
    /// instruction for the caller's clamp to cut, never a retry-now one.
    FutureDate(Duration),
    /// Present, non-empty, and neither wire form: garbage, a negative, an
    /// obsolete HTTP-date form (RFC 850, asctime), or a date whose zone this
    /// parser does not honour. No instruction a caller can act on.
    Unparsable,
}

/// Classify one `Retry-After` header value against `now`.
///
/// `now` is a parameter, not a clock read inside: that is what makes the
/// HTTP-date branch assertable with exact values and no clock mock.
///
/// Equivalence, stated once (#3311 S2): a future HTTP-date waits what
/// delta-seconds of the same instant wait. The date form has whole-second
/// resolution, so at a whole-second `now` the two forms agree exactly
/// (pinned by test); a sub-second fraction in `now` can only shorten the
/// date form by that fraction — the instant itself carries no finer
/// information to honour.
#[must_use]
pub(crate) fn parse_retry_after(raw: Option<&str>, now: Timestamp) -> ParsedRetryAfter {
    let Some(raw) = raw else {
        return ParsedRetryAfter::Absent;
    };
    let raw = raw.trim();
    if raw.is_empty() {
        return ParsedRetryAfter::Empty;
    }
    match raw.parse::<u64>() {
        Ok(secs) => return ParsedRetryAfter::DeltaSecs(secs),
        // Digits beyond `u64` are a magnitude, not a syntax error: the
        // parse knows the form and only fails the range. Classified apart
        // from garbage so a caller's clamp — not a fallback — decides.
        Err(err) if *err.kind() == IntErrorKind::PosOverflow => {
            return ParsedRetryAfter::Overflow;
        },
        Err(_) => {},
    }
    // The ZONE token is where date parsers stop agreeing, so it is
    // constrained here, before `jiff` sees the value (measured side by side
    // on `Sun, 06 Nov 1994 08:49:37 <ZONE>` — see `http_date`): parsing an
    // out-of-set zone would not degrade, it would invent a sleep.
    if !http_date::zone_is_chrono_compatible(raw) {
        return ParsedRetryAfter::Unparsable;
    }
    match jiff::fmt::rfc2822::DateTimeParser::new().parse_timestamp(raw) {
        Ok(target) => {
            if target <= now {
                ParsedRetryAfter::PastDate
            } else {
                // A delta too large for `Duration` is still an oversized
                // instruction: saturate and let the caller's clamp decide.
                let requested = Duration::try_from(target - now).unwrap_or(Duration::MAX);
                ParsedRetryAfter::FutureDate(requested)
            }
        },
        Err(_) => match http_date::epoch_second(raw) {
            // `jiff`'s `Timestamp` ends at 9999-12-30T22:00:00Z, so a header
            // past that point is recomputed as wide integer seconds instead
            // of being discarded as unparsable — discarding it would hand a
            // hostile server an immediate retry.
            Some(epoch) => {
                if epoch <= now.as_second() {
                    ParsedRetryAfter::PastDate
                } else {
                    let requested = u64::try_from(epoch - now.as_second())
                        .map_or(Duration::MAX, Duration::from_secs);
                    ParsedRetryAfter::FutureDate(requested)
                }
            },
            None => ParsedRetryAfter::Unparsable,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tue, 08 Dec 2026 01:12:04 GMT — whole-second, so the date and delta
    /// forms of one instant agree exactly.
    fn now_2026() -> Timestamp {
        Timestamp::from_second(1_796_692_324).expect("fixture instant")
    }

    /// The classification table (#3311 S1): one declared verdict per form,
    /// written against the RFC forms, not inferred from any one stack.
    #[test]
    fn classification_table() {
        let now = now_2026();
        let cases: &[(Option<&str>, ParsedRetryAfter)] = &[
            (None, ParsedRetryAfter::Absent),
            (Some(""), ParsedRetryAfter::Empty),
            (Some("   "), ParsedRetryAfter::Empty),
            (Some("5"), ParsedRetryAfter::DeltaSecs(5)),
            (Some("0"), ParsedRetryAfter::DeltaSecs(0)),
            (Some(" 5 "), ParsedRetryAfter::DeltaSecs(5)),
            // Rust's `u64` parser accepts a leading `+`; both stacks accepted
            // it before this extraction, so the shared parser keeps it.
            (Some("+5"), ParsedRetryAfter::DeltaSecs(5)),
            (
                Some("18446744073709551615"),
                ParsedRetryAfter::DeltaSecs(u64::MAX),
            ),
            (Some("18446744073709551616"), ParsedRetryAfter::Overflow),
            (Some("99999999999999999999999"), ParsedRetryAfter::Overflow),
            (Some("garbage"), ParsedRetryAfter::Unparsable),
            (Some("-5"), ParsedRetryAfter::Unparsable),
            (Some("5.5"), ParsedRetryAfter::Unparsable),
            (
                Some("Sun, 06 Nov 1994 08:49:37 GMT"),
                ParsedRetryAfter::PastDate,
            ),
            // Exactly `now` is already past: "at or before" is the boundary.
            (
                Some("Tue, 08 Dec 2026 01:12:04 GMT"),
                ParsedRetryAfter::PastDate,
            ),
            (
                Some("Tue, 08 Dec 2026 01:14:04 GMT"),
                ParsedRetryAfter::FutureDate(Duration::from_secs(120)),
            ),
            // `UTC` is a zone `jiff` accepts and chrono refused; the gate
            // keeps the chrono verdict (see `http_date`).
            (
                Some("Tue, 08 Dec 2026 01:14:04 UTC"),
                ParsedRetryAfter::Unparsable,
            ),
            // 2026-12-08 is a Tuesday: a mismatched weekday is not a date.
            (
                Some("Wed, 08 Dec 2026 01:14:04 GMT"),
                ParsedRetryAfter::Unparsable,
            ),
            // asctime is an obsolete HTTP-date form: never honoured.
            (
                Some("Tue Dec  8 01:14:04 2026"),
                ParsedRetryAfter::Unparsable,
            ),
        ];
        for (raw, want) in cases {
            assert_eq!(parse_retry_after(*raw, now), *want, "{raw:?}");
        }
    }

    /// #3311 S2: the same instant in both wire forms waits the same long.
    #[test]
    fn a_future_date_waits_what_delta_seconds_of_the_same_instant_waits() {
        let now = now_2026();
        assert_eq!(
            parse_retry_after(Some("120"), now),
            ParsedRetryAfter::DeltaSecs(120)
        );
        assert_eq!(
            parse_retry_after(Some("Tue, 08 Dec 2026 01:14:04 GMT"), now),
            ParsedRetryAfter::FutureDate(Duration::from_secs(120))
        );
    }

    /// An instant past `jiff`'s range still classifies as a future wait —
    /// the wide-epoch path, never `Unparsable`.
    #[test]
    fn a_date_beyond_jiff_range_still_classifies_as_future() {
        let parsed = parse_retry_after(Some("Fri, 31 Dec 9999 23:59:59 GMT"), now_2026());
        assert!(
            matches!(parsed, ParsedRetryAfter::FutureDate(delay) if delay > Duration::from_secs(31_536_000 * 100)),
            "{parsed:?}"
        );
    }
}
