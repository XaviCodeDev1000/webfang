//! Cookie extraction/parsing and header/Retry-After adapters.
//!
//! Pure helpers of the fetch guard chain: they read a response, never dial.
//! Extracted verbatim from `wreq_downloader.rs`.

use std::collections::HashMap;

use tracing::warn;
use url::Url;
use wreq::header::HeaderMap;

use super::Cookie;

/// Extract cookies from a wreq response.
pub(super) fn extract_cookies(url: &Url, response: &wreq::Response) -> Vec<Cookie> {
    let mut cookies = Vec::new();

    // Extract cookies from the cookie store via the response cookies
    for cookie in response.cookies() {
        cookies.push(Cookie {
            name: cookie.name().to_string(),
            value: cookie.value().to_string(),
            domain: cookie.domain().unwrap_or("").to_string(),
            path: cookie.path().unwrap_or("/").to_string(),
            http_only: cookie.http_only(),
            secure: cookie.secure(),
        });
    }

    // Also extract Set-Cookie headers for cookies not in the store
    let set_cookie_headers = response.headers().get_all("set-cookie");
    let existing_names: std::collections::HashSet<_> =
        cookies.iter().map(|c| c.name.clone()).collect();

    for header_value in set_cookie_headers {
        if let Ok(value_str) = header_value.to_str() {
            // Parse basic cookie fields from Set-Cookie header
            if let Some(cookie) = parse_set_cookie(value_str, url) {
                if !existing_names.contains(&cookie.name) {
                    cookies.push(cookie);
                }
            }
        }
    }

    cookies
}

/// Parse a Set-Cookie header value into a Cookie struct.
pub(super) fn parse_set_cookie(header: &str, url: &Url) -> Option<Cookie> {
    let parts: Vec<&str> = header.split(';').collect();
    if parts.is_empty() {
        return None;
    }

    let name_value = parts[0].trim();
    let pos = name_value.find('=')?;
    let (name, value) = (
        name_value[..pos].trim().to_string(),
        name_value[pos + 1..].trim().to_string(),
    );

    if name.is_empty() {
        return None;
    }

    let mut domain = url.host_str().unwrap_or("").to_string();
    let mut path = "/".to_string();
    let mut http_only = false;
    let mut secure = false;

    for part in &parts[1..] {
        let part = part.trim().to_lowercase();
        if let Some(val) = part.strip_prefix("domain=") {
            domain = val.trim().to_string();
        } else if let Some(val) = part.strip_prefix("path=") {
            path = val.trim().to_string();
        } else if part == "httponly" {
            http_only = true;
        } else if part == "secure" {
            secure = true;
        }
    }

    Some(Cookie {
        name,
        value,
        domain,
        path,
        http_only,
        secure,
    })
}

/// What the parser read from one `Retry-After` header (#3313 phase 1).
///
/// The honored wait is the only field the ladder sleeps on; `requested_ms`
/// exists so the retry record can state what the server actually asked —
/// before #3313 the pre-clamp ask was discarded inside the parser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct ParsedRetryAfter {
    /// The server's ask before the ceiling cut, when a delta-seconds value
    /// was actually read. `None` when the header was absent or unparsable
    /// (the historical 1 s default then decides `honored_ms`).
    pub requested_ms: Option<u64>,
    /// The wait honored after the cut.
    pub honored_ms: u64,
}

/// Parse the `Retry-After` header (integer seconds) into milliseconds.
///
/// Returns the reading (#3313): the server's ask before the cut when one was
/// read, and the honored wait after it. The honored wait defaults to 1000 ms
/// when the header is absent or unparsable — unchanged.
///
/// `ceiling_ms` is the longest wait this stack will ever sleep for a
/// server-dictated delay (#3293): `WreqDownloader::retry_after_ceiling_ms`, the
/// scraping ceiling capped by the operator's own backoff cap. The cut is never
/// silent — an oversized instruction is a server asking for more than the stack
/// grants, which an operator triaging a slow run needs to see. The
/// multiplication saturates because `u64::MAX` seconds is a value a server can
/// send, and it was a panic in a debug build and a wraparound in release.
///
/// The cut is reported only when a header was actually READ and parsed: the 1 s
/// default an absent or unparsable header falls back to is this stack's own
/// number, never a server instruction, so clamping IT is not a cut and must not
/// log one — a WARN naming a `Retry-After` the server never sent is a false
/// report that sends the operator looking for a header that does not exist.
///
pub(super) fn parse_retry_after_ms(response: &wreq::Response, ceiling_ms: u64) -> ParsedRetryAfter {
    let requested_secs = response
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok());
    let requested_ms = requested_secs.map(|secs| secs.saturating_mul(1000));
    let honored_ms = requested_ms.unwrap_or(1_000).min(ceiling_ms);
    if requested_ms.is_some_and(|requested| honored_ms < requested) {
        warn!(
            requested_ms = requested_ms.unwrap_or_default(),
            honored_ms = honored_ms,
            ceiling_ms = ceiling_ms,
            "Retry-After clamped to the scraping ceiling"
        );
    }
    ParsedRetryAfter {
        requested_ms,
        honored_ms,
    }
}

/// Collect a `wreq` header map into the lowercased, single-valued form the WAF
/// inspection boundary expects (REQ-WAF-01).
///
/// This adapter — and not the inspection logic — is what each HTTP stack keeps local,
/// because `domain` must not learn `wreq` types. Duplicate header names collapse with
/// last-value-wins, which is sound here: every WAF control header is single-valued.
pub(super) fn lowercase_headers(headers: &HeaderMap) -> HashMap<String, String> {
    headers
        .iter()
        .filter_map(|(name, value)| {
            value
                .to_str()
                .ok()
                .map(|v| (name.as_str().to_lowercase(), v.to_string()))
        })
        .collect()
}
