//! Test-only `chrono` names for the frozen `retry_tests.rs`.
//!
//! `retry_tests.rs` is a pinned test file: ODD S4 requires its bytes to be
//! identical before and after the chrono → jiff migration, so its fixture
//! keeps writing `DateTime::parse_from_rfc2822(..).with_timezone(&Utc)` and
//! keeps typing its helper as `DateTime<Utc>`. Rather than unpin the test, the
//! code side supplies those four names over [`Timestamp`] — the one type the
//! production path uses — so the fixture compiles and its assertions run
//! against the real `retry_after_delay`.
//!
//! Fidelity: the verdicts are the ones the fixture pins — IMF-fixdate parses,
//! RFC 850 and asctime do not, and a day name that contradicts the date does
//! not. They come from the same `jiff` RFC 2822 parser the production path
//! uses, which measured the same accept/reject set as chrono 0.4.45.
//!
//! Compiled under `cfg(test)` only: no production type, path or behaviour
//! depends on this module.

use std::marker::PhantomData;

use jiff::Timestamp;

/// `chrono::Utc` — the only timezone the fixture names (as a type and as a
/// value, exactly like chrono's unit struct).
pub(super) struct Utc;

/// `chrono::DateTime<Utc>` — the fixture's helper return type. Copy, because
/// the fixture reuses `now` across several `retry_after_delay` calls.
pub(super) struct DateTime<T = Utc> {
    instant: Timestamp,
    timezone: PhantomData<T>,
}

impl<T> DateTime<T> {
    /// `chrono::DateTime::parse_from_rfc2822`.
    ///
    /// # Errors
    ///
    /// Returns the parser's message when the input is not an RFC 2822 date.
    pub(super) fn parse_from_rfc2822(raw: &str) -> Result<Self, String> {
        jiff::fmt::rfc2822::DateTimeParser::new()
            .parse_timestamp(raw)
            .map(|instant| Self {
                instant,
                timezone: PhantomData,
            })
            .map_err(|error| error.to_string())
    }

    /// `chrono::DateTime::with_timezone` — already UTC here, so it is the
    /// identity.
    pub(super) fn with_timezone(self, _timezone: &Utc) -> Self {
        self
    }
}

impl<T> Clone for DateTime<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for DateTime<T> {}

impl From<DateTime<Utc>> for Timestamp {
    fn from(value: DateTime<Utc>) -> Self {
        value.instant
    }
}
