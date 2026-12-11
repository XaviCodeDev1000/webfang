//! The `Retry-After` reading and its verdict (#3313 phase 1).
//!
//! Split out of `retry.rs` to keep that file under the 500-line ratchet: the
//! claim here is *what the header said* and *which form said it*, not what the
//! ladder does with it. Policy — ceiling, floor, clock — stays in `retry.rs`.

use tracing::debug;

use crate::infrastructure::retry_after::ParsedRetryAfter;

/// One `Retry-After` verdict, both sides of the cut (#3313 phase 1).
///
/// `honored_ms` is the only field the ladder sleeps on; `requested_ms` exists
/// so the retry record can state what the server actually asked before
/// [`crate::infrastructure::downloader::wreq_downloader::WreqDownloader::retry_after_ceiling_ms`] cut it. `None` means no
/// instruction was read (absent, empty or unparsable header) — presence is
/// the signal, so a defaulted `0` would corrupt the corpus count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RetryAfterReading {
    /// The server's ask before the ceiling cut, in milliseconds.
    pub requested_ms: Option<u64>,
    /// The wait honoured after the ladder's policy.
    pub honored_ms: u64,
}

/// Which form decided a `Retry-After` verdict (#3313 phase 1).
///
/// The case rides the verdict so the per-retry WARN can say *why* no wait was
/// honoured: with the case events at `debug!`, an unparsable header would
/// otherwise look exactly like an absent one in production.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RetryAfterCase {
    /// No header at all.
    Absent,
    /// Present but empty once trimmed.
    Empty,
    /// Present and neither wire form.
    Unparsable,
    /// `delay-seconds`, non-zero.
    DeltaSeconds,
    /// `delay-seconds` of zero: the floor-plus-jitter family.
    Zero,
    /// HTTP-date at or before now: the same floor-plus-jitter family.
    PastDate,
    /// HTTP-date in the future.
    HttpDate,
    /// `delay-seconds` beyond `u64`.
    Overflow,
}

impl RetryAfterCase {
    /// The stable token the retry record carries.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Absent => "absent",
            Self::Empty => "empty",
            Self::Unparsable => "unparsable",
            Self::DeltaSeconds => "delta_seconds",
            Self::Zero => "zero",
            Self::PastDate => "past_date",
            Self::HttpDate => "http_date",
            Self::Overflow => "overflow",
        }
    }
}

/// One response's `Retry-After` verdict (#3313 phase 1): the case that
/// decided, plus the reading when the header instructed a wait.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RetryAfterVerdict {
    /// The form that decided this verdict.
    pub case: RetryAfterCase,
    /// The ask and the honoured wait, when the header instructed one.
    pub reading: Option<RetryAfterReading>,
}

impl RetryAfterVerdict {
    /// The honoured wait, when the header instructed one.
    pub(crate) fn honored_ms(&self) -> Option<u64> {
        self.reading.map(|reading| reading.honored_ms)
    }
}

/// What a classified header asked for, in milliseconds (#3313 phase 1).
///
/// The `Some`/`None` split is the instrumentation contract, not the policy:
/// an absent or unparsable header instructs nothing and says so by omission;
/// a past date and an explicit `0` both ask for "now" (`Some(0)`); an
/// overflowing delta is the most hostile magnitude a server can send, never a
/// silent absence. What the ladder then honours for each form is
/// [`crate::infrastructure::downloader::wreq_downloader::WreqDownloader::retry_after_ms`]'s decision.
pub(crate) fn requested_ms_of(parsed: ParsedRetryAfter) -> Option<u64> {
    match parsed {
        ParsedRetryAfter::DeltaSecs(secs) => Some(secs.saturating_mul(1_000)),
        ParsedRetryAfter::FutureDate(delay) => {
            Some(u64::try_from(delay.as_millis()).unwrap_or(u64::MAX))
        },
        ParsedRetryAfter::PastDate => Some(0),
        ParsedRetryAfter::Overflow => Some(u64::MAX),
        ParsedRetryAfter::Absent | ParsedRetryAfter::Empty | ParsedRetryAfter::Unparsable => None,
    }
}

/// Cut a server-requested wait to the ladder ceiling, reporting the cut
/// under `case` when it bites (#3311).
///
/// One helper for the delta-seconds and HTTP-date arms so the two clamps
/// cannot drift apart — and so [`crate::infrastructure::downloader::wreq_downloader::WreqDownloader::retry_after_ms`] stays
/// under the cognitive complexity gate that CI enforces at 30.
///
/// The cut is `debug!`, not `warn!` (#3313): the per-retry record in
/// [`crate::infrastructure::downloader::wreq_downloader::WreqDownloader::log_retry`] is the one WARN a retry emits, and it
/// already carries `retry_after_case`/`requested_ms`/`honored_ms`/`clamped`.
/// A second WARN here doubled every clamped retry.
pub(crate) fn clamped_retry_after_ms(
    requested_ms: u64,
    ceiling_ms: u64,
    case: &'static str,
) -> u64 {
    let honored_ms = requested_ms.min(ceiling_ms);
    if honored_ms < requested_ms {
        debug!(
            retry_after_case = case,
            requested_ms = requested_ms,
            honored_ms = honored_ms,
            ceiling_ms = ceiling_ms,
            "Retry-After clamped to the scraping ceiling"
        );
    }
    honored_ms
}

/// The fields one retry record derives from a verdict (#3313): which form
/// decided, what the server asked, what the ladder honoured, and whether
/// the ceiling cut the ask. Every field is optional on purpose — presence
/// is the signal, so an absent or unparsable header says so by omission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RetryAfterLogFields {
    /// The stable case token of the verdict, when one was read.
    pub case: Option<&'static str>,
    /// What the server asked for, before any ceiling cut.
    pub requested_ms: Option<u64>,
    /// What the ladder honoured, after the cut.
    pub honored_ms: Option<u64>,
    /// Whether the ask was cut (`requested_ms > honored_ms`).
    pub clamped: Option<bool>,
}

/// Derive the retry-record fields from one verdict. A pure restatement of
/// the expressions the record used to inline: a verdict counts as clamped
/// only when a reading asks for more than it honours.
#[must_use]
pub(crate) fn retry_after_log_fields(verdict: Option<&RetryAfterVerdict>) -> RetryAfterLogFields {
    let reading = verdict.and_then(|verdict| verdict.reading);
    RetryAfterLogFields {
        case: verdict.map(|verdict| verdict.case.as_str()),
        requested_ms: reading.and_then(|reading| reading.requested_ms),
        honored_ms: reading.map(|reading| reading.honored_ms),
        clamped: Some(reading.is_some_and(|reading| {
            reading
                .requested_ms
                .is_some_and(|requested| requested > reading.honored_ms)
        })),
    }
}
