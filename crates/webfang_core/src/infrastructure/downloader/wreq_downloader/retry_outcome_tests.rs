//! #3313 phase 1 — per-retry instrumentation presence on the page path.
//!
//! Own file beside `dial_count_tests` (the 500-line ratchet): the claim
//! under test is that a trace can reconstruct, per retry, what the server
//! asked (`requested_ms`), what the ladder honored (`honored_ms`), whether
//! the ceiling cut it (`clamped`), on which `attempt`/`host` — and how each
//! attempt concluded. Presence only: no wait asserted here may differ from
//! the decision suites'.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::infrastructure::observability::test_log_capture::LogBuffer;

/// One server, a hit counter deciding the script: hit 1 answers `status`
/// with `retry_after` when present, every later hit answers 200. Returns
/// (server, hits).
async fn mount_first_then_ok(
    status: u16,
    retry_after: Option<&str>,
) -> (MockServer, Arc<AtomicUsize>) {
    let server = MockServer::start().await;
    let hits = Arc::new(AtomicUsize::new(0));
    let scripted = Arc::clone(&hits);
    let header = retry_after.map(str::to_string);
    Mock::given(method("GET"))
        .respond_with(move |_request: &wiremock::Request| {
            if scripted.fetch_add(1, Ordering::SeqCst) == 0 {
                let mut template = ResponseTemplate::new(status);
                if let Some(header) = &header {
                    template = template.insert_header("retry-after", header.clone());
                }
                template
            } else {
                ResponseTemplate::new(200).set_body_string("<html>recovered</html>")
            }
        })
        .mount(&server)
        .await;
    (server, hits)
}

/// Fetch under the INFO log capture, returning the result and everything
/// captured. The one arrange every record test shares.
async fn fetch_capturing(
    downloader: &WreqDownloader,
    url: &Url,
) -> (Result<FetchedPage, DownloadError>, String) {
    let (buffer, guard) = LogBuffer::capture();
    let result = downloader.fetch(url).await;
    drop(guard);
    (result, buffer.text())
}

/// `fetch_capturing` with the fast knobs every record test shares:
/// ceiling `min(backoff_max=10, 10_000) = 10` ms, so an hour ask clamps
/// to 10 ms and every retry is near-instant.
async fn fetch_capturing_mounted(
    server: &MockServer,
) -> (Result<FetchedPage, DownloadError>, String) {
    let downloader = super::test_support::test_downloader_with_backoff(3, 1, 10);
    let url: Url = server.uri().parse().unwrap();
    fetch_capturing(&downloader, &url).await
}

/// The first WARN line of a capture — the retry record every test here reads.
fn warn_line_of(out: &str) -> &str {
    out.lines()
        .find(|line| line.contains(" WARN "))
        .expect("the retry emits its record")
}

/// #3313 S1: a clamped retry carries the ask, the honored wait, the cut,
/// the attempt and the host — and the successful attempt that follows
/// carries its outcome.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn a_clamped_retry_records_requested_honored_clamped_attempt_host_and_outcome() {
    let (server, hits) = mount_first_then_ok(429, Some("3600")).await;
    let (page, out) = fetch_capturing_mounted(&server).await;

    let page = page.expect("the retry recovers");
    assert_eq!(page.html, "<html>recovered</html>");
    assert_eq!(hits.load(Ordering::SeqCst), 2, "one 429, one recovery");
    for expected in [
        "retry_after_case=\"delta_seconds\"",
        "requested_ms",
        "3600000",
        "honored_ms",
        "clamped=true",
        "attempt=0",
        "host=\"127.0.0.1\"",
        "outcome=\"success\"",
        "delay_uses_retry_after=true",
        "ceiling_ms=10",
    ] {
        assert!(out.contains(expected), "missing {expected:?} in: {out}");
    }
}

/// #3313 S1: one WARN per retry, and it carries the reason. The per-retry
/// record is the only WARN; the `retry_after_case` events are `debug!`, so a
/// clamped retry reports itself once with every field instead of twice.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn a_clamped_retry_emits_one_warn_that_names_its_case() {
    let (server, _hits) = mount_first_then_ok(429, Some("3600")).await;
    let (result, out) = fetch_capturing_mounted(&server).await;
    result.expect("the retry recovers");
    let warns: Vec<&str> = out.lines().filter(|line| line.contains(" WARN ")).collect();
    assert_eq!(
        warns.len(),
        1,
        "one WARN per retry, got {warns:?} in: {out}"
    );
    assert!(
        warns[0].contains("retrying after HTTP status"),
        "the single WARN is the retry record: {out}"
    );
    assert!(
        warns[0].contains("retry_after_case=\"delta_seconds\"")
            && warns[0].contains("clamped=true"),
        "the one WARN names the case and the cut: {out}"
    );
}

/// #3313 S1: an unparsable header instructs nothing — `requested_ms` carries
/// no server ask, `clamped` is false, and the exhausted ladder records its
/// outcome instead of succeeding silently into the void.
///
/// The WARN still names the case (`unparsable`): with the case events at
/// `debug!`, a garbage header must not become indistinguishable from an
/// absent one in production.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn a_garbage_retry_after_records_no_ask_and_the_exhausted_outcome() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "garbage"))
        .mount(&server)
        .await;
    let downloader = super::test_support::test_downloader_with_backoff(1, 1, 10);
    let url: Url = server.uri().parse().unwrap();

    let (result, out) = fetch_capturing(&downloader, &url).await;

    assert!(result.is_err(), "429 forever exhausts the one-retry ladder");
    for expected in ["clamped=false", "host=\"127.0.0.1\"", "retries_exhausted"] {
        assert!(out.contains(expected), "missing {expected:?} in: {out}");
    }
    assert!(
        !out.contains("3600000"),
        "no server ask was ever read, so none may be reported: {out}"
    );
    assert!(
        !out.contains("requested_ms="),
        "the field itself is omitted — presence counts presences: {out}"
    );
    let warn_line = warn_line_of(&out);
    assert!(
        warn_line.contains("retry_after_case=\"unparsable\""),
        "the WARN must distinguish a garbage header from an absent one: {warn_line}"
    );
}

/// #3313 PR-1b (B1): a 503 retry record names the case the server sent and
/// what it asked — and states by omission, plus `delay_uses_retry_after`,
/// that the ladder did NOT use it: no `honored_ms`, no `clamped`. The
/// delay asserted is the exponential step (1 ms at these knobs), never
/// the ask.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn a_503_retry_records_the_case_and_that_the_header_was_not_used() {
    for (header, case, requested) in [
        (Some("3600"), "delta_seconds", Some("requested_ms=3600000")),
        (Some("5"), "delta_seconds", Some("requested_ms=5000")),
        (Some("0"), "zero", Some("requested_ms=0")),
        (Some("Wed, 01 Jan 2042 00:00:00 GMT"), "http_date", None),
        (Some("garbage"), "unparsable", None),
        (None, "absent", None),
    ] {
        let (server, hits) = mount_first_then_ok(503, header).await;
        let (page, out) = fetch_capturing_mounted(&server).await;

        assert!(page.is_ok(), "503 with {header:?} must recover on retry");
        assert_eq!(hits.load(Ordering::SeqCst), 2, "one 503, one recovery");
        let warn_line = warn_line_of(&out);
        for expected in [
            format!("retry_after_case=\"{case}\""),
            "delay_uses_retry_after=false".to_string(),
            "ceiling_ms=10".to_string(),
            "delay_ms=1".to_string(),
        ] {
            assert!(
                warn_line.contains(&expected),
                "{header:?}: missing {expected:?} in: {warn_line}"
            );
        }
        if let Some(requested) = requested {
            assert!(
                warn_line.contains(requested),
                "{header:?}: missing {requested:?} in: {warn_line}"
            );
        }
        assert!(
            !warn_line.contains("honored_ms="),
            "503 with {header:?}: honored_ms must be absent, not a number: {warn_line}"
        );
        assert!(
            !warn_line.contains("clamped="),
            "503 with {header:?}: clamped must be absent, not false: {warn_line}"
        );
    }
}

/// #3313 PR-1b: a non-503 5xx still reads no header — the case is absent
/// (meaning "not read"), `clamped` keeps today's emission, and the new
/// fields state the header was not used.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn a_500_retry_records_no_case_and_no_header_use() {
    let (server, _hits) = mount_first_then_ok(500, Some("3600")).await;
    let (result, out) = fetch_capturing_mounted(&server).await;
    result.expect("the retry recovers");
    let warn_line = warn_line_of(&out);
    for expected in [
        "status=500",
        "clamped=false",
        "delay_uses_retry_after=false",
        "ceiling_ms=10",
    ] {
        assert!(
            warn_line.contains(expected),
            "missing {expected:?} in: {warn_line}"
        );
    }
    assert!(
        !warn_line.contains("retry_after_case="),
        "a non-503 5xx reads no header: the case must be absent: {warn_line}"
    );
    assert!(
        !warn_line.contains("requested_ms="),
        "the 500 header was never read, so no ask may be reported: {warn_line}"
    );
}

/// #3313 PR-1b: `delay_uses_retry_after` derives from the delay verdict's
/// reading alone — true when a 429 carried a header the ladder fed to the
/// delay computation, false when it carried none. `ceiling_ms` rides
/// along at the same effective ceiling in both shapes.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn a_429_retry_records_delay_uses_by_header_presence() {
    for (header, delay_uses) in [(Some("3600"), true), (None, false)] {
        let (server, _hits) = mount_first_then_ok(429, header).await;
        let (result, out) = fetch_capturing_mounted(&server).await;
        result.expect("the retry recovers");
        let warn_line = warn_line_of(&out);
        for expected in [
            format!("delay_uses_retry_after={delay_uses}"),
            "ceiling_ms=10".to_string(),
        ] {
            assert!(
                warn_line.contains(&expected),
                "{header:?}: missing {expected:?} in: {warn_line}"
            );
        }
        if header.is_none() {
            assert!(
                warn_line.contains("retry_after_case=\"absent\""),
                "a headerless 429 still names its case: {warn_line}"
            );
        }
    }
}
