//! UTC timestamps — `jiff`, with the wire bytes `chrono` produced pinned.
//!
//! WebFang migrated its date-time dependency from `chrono` to `jiff` (an
//! `rmcp` 3.12 bump made `chrono` optional, and this crate no longer needs
//! it). The *types* moved; the *bytes* must not: every persisted shape below
//! was written by `chrono` and is read back by resume files, checkpoints,
//! JSONL exports and vector streams. Changing them silently would strand the
//! data already on disk.
//!
//! Three chrono shapes are reproduced here, byte for byte:
//!
//! - **serde (`DateTime<Utc>`)** → RFC 3339 with a `Z` suffix and
//!   `SecondsFormat::AutoSi` fractional digits: `2026-01-01T12:00:00Z`,
//!   `…00.100Z`, `…00.123456Z`, `…00.123456789Z`.
//! - **`DateTime<Utc>::to_rfc3339()`** → the same, but with a `+00:00`
//!   offset instead of `Z` (`…00.100+00:00`). Used by the JSONL
//!   `timestamp_utc` field, the vector-stream header and the retention
//!   cutoff string.
//! - **`format("%Y-%m-%dT%H:%M:%S%z")`** → `2026-01-01T12:00:00+0000`. That
//!   is `jiff`'s own `strftime`, no helper needed.
//!
//! `jiff`'s `Display` is *not* a replacement: it trims every trailing zero
//! (`.100` → `.1`), which is a different string for the same instant. The
//! helpers below pass an explicit printer precision so the digit count is
//! chrono's grouping (0, 3, 6 or 9 digits, never trimmed).
//!
//! Parsing is deliberately liberal: `jiff` reads `Z`, `+00:00` and any
//! fractional precision, so state files written by the `chrono` build keep
//! loading.

use std::str::FromStr;

use jiff::fmt::temporal::DateTimePrinter;
use jiff::tz::Offset;
use jiff::Timestamp;
use serde::{Deserialize, Deserializer, Serializer};

/// Fractional-second digit count chrono's `SecondsFormat::AutoSi` prints:
/// 0, 3, 6 or 9 — the shortest that is *exact*, with the group's trailing
/// zeros kept (`.100`, not `.1`).
fn auto_si_digits(subsecond_nanosecond: i32) -> u8 {
    if subsecond_nanosecond == 0 {
        0
    } else if subsecond_nanosecond % 1_000_000 == 0 {
        3
    } else if subsecond_nanosecond % 1_000 == 0 {
        6
    } else {
        9
    }
}

fn printer(timestamp: Timestamp) -> DateTimePrinter {
    DateTimePrinter::new().precision(Some(auto_si_digits(timestamp.subsec_nanosecond())))
}

/// RFC 3339 in UTC with a `Z` suffix, the string `chrono`'s serde emitted for
/// `DateTime<Utc>` — e.g. `2026-01-01T12:00:00.100Z`.
#[must_use]
pub fn rfc3339_z(timestamp: Timestamp) -> String {
    printer(timestamp).timestamp_to_string(&timestamp)
}

/// RFC 3339 with a `+00:00` offset, exactly `chrono`'s
/// `DateTime<Utc>::to_rfc3339()` — e.g. `2026-01-01T12:00:00.100+00:00`.
///
/// The database and vector-stream columns hold this shape; it is a different
/// string from [`rfc3339_z`] for the same instant, and both are load-bearing.
#[must_use]
pub fn rfc3339_offset(timestamp: Timestamp) -> String {
    printer(timestamp).timestamp_with_offset_to_string(&timestamp, Offset::UTC)
}

fn parse_timestamp<E: serde::de::Error>(raw: &str) -> Result<Timestamp, E> {
    Timestamp::from_str(raw).map_err(E::custom)
}

/// serde adapters that keep chrono's `Z`-suffixed RFC 3339 on the wire.
///
/// Use `#[serde(with = "crate::domain::timestamp::rfc3339_z_serde")]` on a
/// `Timestamp` field, or the [`rfc3339_z_serde::option`] submodule for an
/// `Option<Timestamp>`.
pub mod rfc3339_z_serde {
    use super::{parse_timestamp, rfc3339_z, Deserialize, Deserializer, Serializer, Timestamp};

    /// Serialize as `2026-01-01T12:00:00Z`.
    ///
    /// # Errors
    ///
    /// Propagates the serializer's error.
    pub fn serialize<S: Serializer>(
        timestamp: &Timestamp,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&rfc3339_z(*timestamp))
    }

    /// Deserialize any RFC 3339 string (`Z`, `+00:00`, any fractional
    /// precision) into a [`Timestamp`].
    ///
    /// # Errors
    ///
    /// Returns a deserialization error when the input is not an RFC 3339
    /// string with an offset.
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Timestamp, D::Error> {
        let raw = String::deserialize(deserializer)?;
        parse_timestamp(&raw)
    }

    /// The `Option<Timestamp>` counterpart: `null` stays `null`.
    pub mod option {
        use super::{parse_timestamp, rfc3339_z, Deserialize, Deserializer, Serializer, Timestamp};

        /// Serialize `Some` as `2026-01-01T12:00:00Z` and `None` as `null`.
        ///
        /// # Errors
        ///
        /// Propagates the serializer's error.
        pub fn serialize<S: Serializer>(
            timestamp: &Option<Timestamp>,
            serializer: S,
        ) -> Result<S::Ok, S::Error> {
            match timestamp {
                Some(timestamp) => serializer.serialize_some(&rfc3339_z(*timestamp)),
                None => serializer.serialize_none(),
            }
        }

        /// Deserialize `null` or any RFC 3339 string.
        ///
        /// # Errors
        ///
        /// Returns a deserialization error when a present value is not an
        /// RFC 3339 string with an offset.
        pub fn deserialize<'de, D: Deserializer<'de>>(
            deserializer: D,
        ) -> Result<Option<Timestamp>, D::Error> {
            let raw = Option::<String>::deserialize(deserializer)?;
            match raw {
                Some(raw) => parse_timestamp(&raw).map(Some),
                None => Ok(None),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(second: i64, nanosecond: i32) -> String {
        rfc3339_z(Timestamp::new(second, nanosecond).expect("valid timestamp"))
    }

    /// The expected strings are `chrono` 0.4's `DateTime<Utc>` serde output —
    /// the exact bytes every persisted webfang file already holds.
    #[test]
    fn rfc3339_z_matches_chronos_serde_output() {
        assert_eq!(at(1_735_689_600, 0), "2025-01-01T00:00:00Z");
        assert_eq!(at(1_735_689_600, 100_000_000), "2025-01-01T00:00:00.100Z");
        assert_eq!(
            at(1_735_689_600, 123_456_000),
            "2025-01-01T00:00:00.123456Z"
        );
        assert_eq!(
            at(1_735_689_600, 123_456_789),
            "2025-01-01T00:00:00.123456789Z"
        );
        assert_eq!(at(0, 0), "1970-01-01T00:00:00Z");
    }

    /// `to_rfc3339()` differs from the serde shape only in the offset.
    #[test]
    fn rfc3339_offset_matches_chronos_to_rfc3339() {
        let offset = |second: i64, nanosecond: i32| {
            rfc3339_offset(Timestamp::new(second, nanosecond).expect("valid timestamp"))
        };
        assert_eq!(offset(1_735_689_600, 0), "2025-01-01T00:00:00+00:00");
        assert_eq!(
            offset(1_735_689_600, 100_000_000),
            "2025-01-01T00:00:00.100+00:00"
        );
        assert_eq!(
            offset(1_735_689_600, 123_456_789),
            "2025-01-01T00:00:00.123456789+00:00"
        );
    }

    /// The strftime shape the Obsidian metadata writes.
    #[test]
    fn strftime_offset_keeps_chronos_compact_form() {
        let timestamp = Timestamp::new(1_735_689_600, 0).expect("valid timestamp");
        assert_eq!(
            timestamp.strftime("%Y-%m-%dT%H:%M:%S%z").to_string(),
            "2025-01-01T00:00:00+0000"
        );
    }

    /// A chrono-written string must still parse, at any precision and offset
    /// spelling — resume files, checkpoints and exports are read back.
    #[test]
    fn chrono_written_strings_still_parse() {
        for (raw, expected) in [
            ("2026-08-21T12:00:00Z", "2026-08-21T12:00:00Z"),
            ("2026-08-21T12:00:00+00:00", "2026-08-21T12:00:00Z"),
            ("2026-08-21T12:00:00.100+00:00", "2026-08-21T12:00:00.100Z"),
            (
                "2026-08-21T12:00:00.123456789Z",
                "2026-08-21T12:00:00.123456789Z",
            ),
        ] {
            let parsed: Timestamp = raw.parse().expect("RFC 3339 with an offset");
            assert_eq!(rfc3339_z(parsed), expected, "input: {raw}");
        }
    }
}
