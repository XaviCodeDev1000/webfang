//! IMF-fixdate → Unix epoch seconds, in wide `i64`.
//!
//! `Retry-After`'s HTTP-date form (RFC 9110 §10.2.3) is parsed by `jiff`'s
//! RFC 2822 parser, which converts straight into a `jiff::Timestamp` — and a
//! `Timestamp` stops at 9999-12-30T22:00:00Z. `chrono`, the pre-migration
//! parser, reached the end of year 9999, so `Fri, 31 Dec 9999 23:59:59 GMT`
//! used to produce a delay (then clamped to the honored ceiling) and would now
//! be discarded as unparsable. Narrowing a range must not hand a hostile
//! header an immediate retry, so the instant is recomputed here as plain `i64`
//! seconds off `jiff`'s civil calendar, which has no such ceiling.
//!
//! Called by `super::parse_retry_after`, the shared classifier both the page
//! ladder and the embeddings stack read (#3311) — the verdicts below are the
//! parity contract between them.
//!
//! Scope: this runs **only** when `jiff` refused the value. The DATE/TIME
//! grammar below is `jiff`'s — day name + comma, 1-2 digit day, 3-letter
//! month, 4-digit year, `HH:MM:SS`, one zone token, no trailing input — but
//! the ZONE set is not: it is constrained to the one chrono 0.4.45 accepted,
//! and [`zone_is_chrono_compatible`] is the gate every caller passes first.
//! Measured side by side on `Sun, 06 Nov 1994 08:49:37 <ZONE>` with chrono
//! 0.4.45 and jiff 1.1.0: `chrono_only=0`, `jiff_only=17577` — jiff also
//! accepts every other 3-letter uppercase abbreviation (`UTC`, `WET`, `BST`,
//! `CET`, `MET`, `EET`, `XYZ`, and 17 570 more), so `… UTC` is **not** an
//! IMF-fixdate for this module even though jiff parses it. chrono's zone set is
//! 35 alphabetic tokens — the named obs-zone forms
//! `GMT UT Z EDT EST CDT CST MDT MST PDT PST`, and any other single letter
//! except `J` — plus `±` followed by exactly four ASCII digits. `None` (from the gate
//! or from this parser) is the same answer chrono gave for the two obsolete
//! HTTP-date forms (RFC 850, asctime) and for malformed input, so the caller's
//! "unparsable → exponential backoff" path is unchanged.

use jiff::civil::{Date, Weekday};

/// Day-name abbreviations RFC 2822 §4.3 defines, lowercased for a
/// case-insensitive match (both parsers accepted any case).
const DAY_NAMES: [(&str, Weekday); 7] = [
    ("mon", Weekday::Monday),
    ("tue", Weekday::Tuesday),
    ("wed", Weekday::Wednesday),
    ("thu", Weekday::Thursday),
    ("fri", Weekday::Friday),
    ("sat", Weekday::Saturday),
    ("sun", Weekday::Sunday),
];

/// Month abbreviations with their 1-based number.
const MONTH_NAMES: [(&str, i8); 12] = [
    ("jan", 1),
    ("feb", 2),
    ("mar", 3),
    ("apr", 4),
    ("may", 5),
    ("jun", 6),
    ("jul", 7),
    ("aug", 8),
    ("sep", 9),
    ("oct", 10),
    ("nov", 11),
    ("dec", 12),
];

/// `Fri, 31 Dec 9999 23:59:59 GMT` → seconds since the Unix epoch.
///
/// `None` when the value is not an IMF-fixdate in the grammar this module
/// documents (including a day name that does not match the date, which both
/// parsers rejected).
pub(super) fn epoch_second(raw: &str) -> Option<i64> {
    let (day_name, rest) = raw.split_once(',')?;
    let weekday = day_name_of(day_name)?;
    // RFC 2822 folding whitespace is legal here, but trailing input is not:
    // `chrono` rejected `… GMT ` as "trailing input" and must keep doing so.
    if rest.ends_with([' ', '\t']) {
        return None;
    }
    let mut fields = rest.split_ascii_whitespace();
    let day: i8 = fields.next()?.parse().ok()?;
    let month = month_of(fields.next()?)?;
    let year = four_digit_year(fields.next()?)?;
    let (hour, minute, second) = time_of_day(fields.next()?)?;
    let offset_seconds = zone_offset_seconds(fields.next()?)?;
    if fields.next().is_some() {
        return None;
    }

    let date = Date::new(year, month, day).ok()?;
    if date.weekday() != weekday {
        return None;
    }
    let epoch_day = -i64::from(date.until(Date::new(1970, 1, 1).ok()?).ok()?.get_days());
    let seconds_of_day = hour * 3_600 + minute * 60 + second;
    epoch_day
        .checked_mul(86_400)?
        .checked_add(seconds_of_day)?
        .checked_sub(i64::from(offset_seconds))
}

fn day_name_of(name: &str) -> Option<Weekday> {
    DAY_NAMES
        .iter()
        .find(|(abbreviation, _)| name.eq_ignore_ascii_case(abbreviation))
        .map(|(_, weekday)| *weekday)
}

fn month_of(name: &str) -> Option<i8> {
    MONTH_NAMES
        .iter()
        .find(|(abbreviation, _)| name.eq_ignore_ascii_case(abbreviation))
        .map(|(_, month)| *month)
}

/// Exactly four ASCII digits: the IMF-fixdate year. The two-digit obs-year
/// form is always in range, so `jiff` answered it already.
fn four_digit_year(field: &str) -> Option<i16> {
    if field.len() != 4 || !field.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    field.parse().ok()
}

fn time_of_day(field: &str) -> Option<(i64, i64, i64)> {
    let mut parts = field.split(':');
    let hour = two_digits(parts.next()?)?;
    let minute = two_digits(parts.next()?)?;
    let second = two_digits(parts.next()?)?;
    if parts.next().is_some() || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    Some((hour, minute, second))
}

fn two_digits(field: &str) -> Option<i64> {
    if field.len() != 2 || !field.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    field.parse().ok()
}

/// The named obs-zone forms chrono 0.4.45's RFC 2822 parser accepted
/// (`format::scan::timezone_offset_2822`), as seconds east of UTC. `Z` is a
/// *name* in that table, which is why the single-letter arm below never matches
/// it twice. `UTC` is deliberately absent: chrono rejected it, and jiff's
/// accepting it is the regression [`zone_is_chrono_compatible`] undoes.
const CHRONO_ZONE_NAMES: [(&str, i32); 11] = [
    ("gmt", 0),
    ("ut", 0),
    ("z", 0),
    ("edt", -4 * 3_600),
    ("est", -5 * 3_600),
    ("cdt", -5 * 3_600),
    ("cst", -6 * 3_600),
    ("mdt", -6 * 3_600),
    ("mst", -7 * 3_600),
    ("pdt", -7 * 3_600),
    ("pst", -8 * 3_600),
];

/// Whether `raw` — an already-trimmed `Retry-After` value — carries a zone
/// token inside the set chrono 0.4.45 accepted, i.e. one this module may treat
/// as an IMF-fixdate at all.
///
/// The zone token is `raw`'s last whitespace-separated token. The gate exists
/// because `jiff` widened the set: measured against chrono 0.4.45 on
/// `Sun, 06 Nov 1994 08:49:37 <ZONE>`, `chrono_only=0` and `jiff_only=17577`
/// (every other 3-letter uppercase abbreviation: `UTC`, `WET`, `BST`, `CET`,
/// `MET`, `EET`, `XYZ`, …). A parser that answers `Some` where chrono answered
/// `None` does not degrade to backoff — it sleeps — so the answer that must be
/// preserved is decided before `jiff` is asked.
///
/// Case-insensitively, as chrono's own table is (both its named forms and its
/// military-letter arm use `eq_ignore_ascii_case`).
pub(super) fn zone_is_chrono_compatible(raw: &str) -> bool {
    raw.split_ascii_whitespace()
        .next_back()
        .is_some_and(zone_token_is_chrono_accepted)
}

/// Whether one zone token is inside chrono 0.4.45's accepted set: a named
/// obs-zone form, any other single letter but `J`, or `±HHMM`.
fn zone_token_is_chrono_accepted(zone: &str) -> bool {
    if CHRONO_ZONE_NAMES
        .iter()
        .any(|(name, _)| zone.eq_ignore_ascii_case(name))
    {
        return true;
    }
    let bytes = zone.as_bytes();
    // A single military letter (every letter but `J`) meant UTC.
    if bytes.len() == 1 {
        return bytes[0].is_ascii_alphabetic() && !bytes[0].eq_ignore_ascii_case(&b'j');
    }
    // `±HHMM`: a sign followed by exactly four ASCII digits — the only numeric
    // form either parser accepted (`±HH:MM` never did).
    if bytes.len() != 5 || !matches!(bytes[0], b'+' | b'-') {
        return false;
    }
    bytes[1..].iter().all(u8::is_ascii_digit)
}

/// The zone forms chrono 0.4.45 accepted, as seconds east of UTC.
fn zone_offset_seconds(field: &str) -> Option<i32> {
    if let Some((_, offset)) = CHRONO_ZONE_NAMES
        .iter()
        .find(|(abbreviation, _)| field.eq_ignore_ascii_case(abbreviation))
    {
        return Some(*offset);
    }
    // A single military letter (J is omitted, as in both parsers) meant UTC.
    let bytes = field.as_bytes();
    if bytes.len() == 1 && bytes[0].is_ascii_alphabetic() && !field.eq_ignore_ascii_case("j") {
        return Some(0);
    }
    // `±HHMM`: the only numeric form either parser accepted (`±HH:MM` never did).
    let (sign, digits) = match bytes.first()? {
        b'+' => (1, &field[1..]),
        b'-' => (-1, &field[1..]),
        _ => return None,
    };
    if digits.len() != 4 {
        return None;
    }
    let hours = two_digits(&digits[..2])?;
    let minutes = two_digits(&digits[2..])?;
    if hours > 23 || minutes > 59 {
        return None;
    }
    let offset = i32::try_from(hours * 3_600 + minutes * 60).ok()?;
    Some(sign * offset)
}

#[cfg(test)]
mod tests {
    use super::zone_token_is_chrono_accepted;

    /// The zone set is the one chrono 0.4.45 accepted and jiff 1.1.0 does not:
    /// pinning both directions keeps a future `jiff` upgrade from quietly
    /// widening the 17 577 tokens it already over-accepts back into a sleep.
    #[test]
    fn chrono_zone_set_is_pinned_over_the_measured_tokens() {
        let accepted = [
            "GMT", "UT", "Z", "EST", "PDT", "A", "M", "Y", "+0000", "+1400", "-1200", "+0530",
        ];
        let rejected = ["UTC", "XYZ", "WET", "BST", "CET", "J", "GMT2", "+00:00"];
        assert_eq!(accepted.map(zone_token_is_chrono_accepted), [true; 12]);
        assert_eq!(rejected.map(zone_token_is_chrono_accepted), [false; 8]);
    }
}
