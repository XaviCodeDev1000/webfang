//! #3313 PR-1a — outcome matrix for `WreqDownloader::fetch_inner`.
//!
//! Typed capture (the `retry_after_loop_tests` WarnLayer pattern, widened
//! to every classified message): each scenario asserts that EVERY logical
//! request emitted exactly one classified event — a retry-class WARN when
//! another request followed, the single `attempt outcome` when none did —
//! and nothing else. Written RED-first (see the mission record); these
//! assertions must stay green. Each test also pins behaviour (hits/waits/
//! variants) in the same arrange; tail rows live in
//! `retry_outcome_matrix_tail_tests`, which imports the capture harness here.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio_util::sync::CancellationToken;
use tracing_subscriber::layer::SubscriberExt;
use wiremock::{MockServer, ResponseTemplate};

use super::test_support::{
    ensure_waf_inspector, fixture_default, fixture_with_timeout, mount_always_slow,
    mount_first_attempt_then_distinct_ua, mount_get, mount_slow_then_fast, mount_waf_challenge,
    observed_waits, received_count, test_downloader, test_downloader_with_backoff,
    test_downloader_with_rotation_pool, test_downloader_with_timeout,
};
use super::*;

pub(super) const MSG_OUTCOME: &str = "attempt outcome";
pub(super) const MSG_RETRY_STATUS: &str = "retrying after HTTP status";
pub(super) const MSG_RETRY_TRANSPORT: &str = "transport failure fetching URL — retrying";
pub(super) const MSG_RETRY_ROTATION: &str = "403 Forbidden — retrying with rotated User-Agent";
pub(super) const MSG_WAF: &str = "WAF/CAPTCHA challenge detected on a non-2xx response";

const CLASSIFIED: [&str; 5] = [
    MSG_OUTCOME,
    MSG_RETRY_STATUS,
    MSG_RETRY_TRANSPORT,
    MSG_RETRY_ROTATION,
    MSG_WAF,
];

/// One classified event with its typed fields. Absence of a field in the
/// event is `None` here — presence is the signal (the `requested_ms`
/// precedent), never a defaulted 0.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Recorded {
    pub(super) message: String,
    pub(super) attempt: Option<u64>,
    pub(super) status: Option<u64>,
    pub(super) outcome: Option<String>,
    pub(super) delay_ms: Option<u64>,
    pub(super) ua_rotated: Option<bool>,
    pub(super) requested_ms: Option<u64>,
    pub(super) honored_ms: Option<u64>,
    pub(super) clamped: Option<bool>,
    pub(super) retry_after_case: Option<String>,
    /// The rotated UA the rotation WARN announces (#3490): presence proves the
    /// WARN agrees with the UA actually sent; absence is the unconditional-WARN
    /// bug the field was added to catch.
    pub(super) ua: Option<String>,
}

#[derive(Default)]
struct Fields {
    message: Option<String>,
    attempt: Option<u64>,
    status: Option<u64>,
    outcome: Option<String>,
    delay_ms: Option<u64>,
    ua_rotated: Option<bool>,
    requested_ms: Option<u64>,
    honored_ms: Option<u64>,
    clamped: Option<bool>,
    retry_after_case: Option<String>,
    ua: Option<String>,
}

impl tracing::field::Visit for Fields {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.message = Some(format!("{value:?}").trim_matches('"').to_string());
        }
    }

    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        match field.name() {
            "outcome" => self.outcome = Some(value.to_string()),
            "retry_after_case" => self.retry_after_case = Some(value.to_string()),
            "ua" => self.ua = Some(value.to_string()),
            _ => {},
        }
    }

    fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
        match field.name() {
            "attempt" => self.attempt = Some(value),
            "status" => self.status = Some(value),
            "delay_ms" => self.delay_ms = Some(value),
            "requested_ms" => self.requested_ms = Some(value),
            "honored_ms" => self.honored_ms = Some(value),
            _ => {},
        }
    }

    fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {
        match field.name() {
            "ua_rotated" => self.ua_rotated = Some(value),
            "clamped" => self.clamped = Some(value),
            _ => {},
        }
    }
}

/// Captured classified events, in emission order.
#[derive(Default)]
pub(super) struct MatrixLog {
    events: Mutex<Vec<Recorded>>,
}

impl MatrixLog {
    pub(super) fn events(&self) -> Vec<Recorded> {
        self.events
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone()
    }
}

struct MatrixLayer(Arc<MatrixLog>);

impl<S: tracing::Subscriber> tracing_subscriber::layer::Layer<S> for MatrixLayer {
    fn on_event(
        &self,
        event: &tracing::Event<'_>,
        _context: tracing_subscriber::layer::Context<'_, S>,
    ) {
        let mut fields = Fields::default();
        event.record(&mut fields);
        let Some(message) = fields.message.clone() else {
            return;
        };
        if CLASSIFIED.contains(&message.as_str()) {
            self.0
                .events
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .push(Recorded {
                    message,
                    attempt: fields.attempt,
                    status: fields.status,
                    outcome: fields.outcome,
                    delay_ms: fields.delay_ms,
                    ua_rotated: fields.ua_rotated,
                    requested_ms: fields.requested_ms,
                    honored_ms: fields.honored_ms,
                    clamped: fields.clamped,
                    retry_after_case: fields.retry_after_case,
                    ua: fields.ua,
                });
        }
    }
}

/// Install the capture layer as the default subscriber. The returned
/// guard must outlive the fetch (drop it after the events are read); it is
/// boxed because `tracing` does not name the guard type at a stable path.
pub(super) fn capture_layer() -> (Arc<MatrixLog>, Box<dyn std::any::Any>) {
    let log = Arc::new(MatrixLog::default());
    let guard = tracing::subscriber::set_default(
        tracing_subscriber::registry().with(MatrixLayer(Arc::clone(&log))),
    );
    (log, Box::new(guard))
}

pub(super) fn only_outcome(events: &[Recorded]) -> &Recorded {
    let outcomes: Vec<&Recorded> = events.iter().filter(|e| e.message == MSG_OUTCOME).collect();
    assert_eq!(
        outcomes.len(),
        1,
        "exactly one outcome expected: {events:?}"
    );
    outcomes[0]
}

/// Assert the one outcome event's classification fields in one place, so
/// every row reads as a single expectation instead of five near-identical
/// assert blocks (dedup for the jscpd ratchet, #3313 CI fix).
pub(super) fn assert_outcome(
    event: &Recorded,
    outcome: &str,
    attempt: u64,
    status: Option<u64>,
    ua_rotated: Option<bool>,
) {
    assert_eq!(event.message, MSG_OUTCOME);
    assert_eq!(event.outcome.as_deref(), Some(outcome));
    assert_eq!(event.attempt, Some(attempt));
    assert_eq!(event.status, status);
    assert_eq!(event.ua_rotated, ua_rotated);
}

/// Assert one transport retry record: no response, slept delay present.
pub(super) fn assert_transport_retry(event: &Recorded, attempt: u64, delay_ms: u64) {
    assert_eq!(event.message, MSG_RETRY_TRANSPORT);
    assert_eq!(event.attempt, Some(attempt));
    assert_eq!(event.status, None, "a transport failure has no response");
    assert_eq!(event.delay_ms, Some(delay_ms));
}

/// Row 1: zero requests, zero events (the invariant's declared exception).
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_entry_cancelled_fetch_emits_no_event() {
    let server = MockServer::start().await;
    mount_get(&server, ResponseTemplate::new(200)).await;
    let cancel = CancellationToken::new();
    cancel.cancel();
    let dl = test_downloader_with_timeout(2, 10, 50).with_cancel_token(cancel);
    let url: Url = server.uri().parse().unwrap();

    let (log, _guard) = capture_layer();
    let err = dl.fetch(&url).await.expect_err("entry-cancelled fetch");
    assert!(matches!(err, DownloadError::Cancelled), "got {err:?}");
    assert_eq!(received_count(&server).await, 0);
    assert!(observed_waits(&dl).is_empty(), "no wait may be recorded");
    assert!(
        log.events().is_empty(),
        "zero requests must emit zero events: {:?}",
        log.events()
    );
}

/// Row 2: one request, one success outcome.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_direct_200_emits_one_success_outcome() {
    let server = MockServer::start().await;
    mount_get(
        &server,
        ResponseTemplate::new(200).set_body_string("<html>ok</html>"),
    )
    .await;
    let dl = test_downloader_with_backoff(2, 10, 50);
    let url: Url = server.uri().parse().unwrap();

    let (log, _guard) = capture_layer();
    dl.fetch(&url).await.expect("200 recovers");
    let events = log.events();
    assert_eq!(events.len(), 1, "one request, one event: {events:?}");
    assert_outcome(only_outcome(&events), "success", 0, Some(200), None);
    assert_eq!(received_count(&server).await, 1);
    assert!(observed_waits(&dl).is_empty());
}

/// Row 3: transport retry WARN first (now carrying the slept delay), the
/// recovery's outcome second.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_transport_retry_emits_warn_with_delay_then_success() {
    let server = MockServer::start().await;
    mount_slow_then_fast(&server).await;
    let dl = test_downloader_with_timeout(2, 10, 50);
    let url: Url = format!("{}/slow", server.uri()).parse().unwrap();

    let (log, _guard) = capture_layer();
    dl.fetch(&url).await.expect("the retry recovers");
    let events = log.events();
    assert_eq!(events.len(), 2, "two requests, two events: {events:?}");
    assert_transport_retry(&events[0], 0, 10);
    assert_outcome(&events[1], "success", 1, Some(200), None);
    assert_eq!(received_count(&server).await, 2);
    assert_eq!(
        observed_waits(&dl),
        [10],
        "one recorded backoff of backoff(0)=10 ms"
    );
}

/// Rows 4/15: transport forever — two retry WARNs, then a `transport_error`
/// outcome with NO status (the dial that ends the ladder got no response).
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_transport_exhaustion_emits_transport_error_without_status() {
    let server = MockServer::start().await;
    mount_always_slow(&server).await;
    let dl = test_downloader_with_timeout(2, 10, 50);
    let url: Url = format!("{}/slow", server.uri()).parse().unwrap();

    let (log, _guard) = capture_layer();
    let err = dl
        .fetch(&url)
        .await
        .expect_err("transport forever exhausts");
    assert!(
        matches!(err, DownloadError::Timeout { .. }),
        "expected the transport Timeout, got {err:?}"
    );
    let events = log.events();
    assert_eq!(events.len(), 3, "three requests, three events: {events:?}");
    assert_transport_retry(&events[0], 0, 10);
    assert_transport_retry(&events[1], 1, 20);
    assert_outcome(only_outcome(&events), "transport_error", 2, None, None);
    assert_eq!(
        received_count(&server).await,
        3,
        "1 + 2 retries hit the mock"
    );
    assert_eq!(
        observed_waits(&dl),
        [10, 20],
        "backoff(0) then backoff(1), none after the last"
    );
}

/// Row 5a: a permanent failure is an outcome, not silence.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_permanent_failure_emits_permanent_error() {
    let dl = test_downloader_with_timeout(3, 10, 50);
    let url = Url::parse("ftp://example.com/x").expect("parseable scheme");
    let started = std::time::Instant::now();

    let (log, _guard) = capture_layer();
    let err = dl.fetch(&url).await.expect_err("ftp must fail");
    assert!(matches!(err, DownloadError::InvalidUrl(_)), "got {err:?}");
    assert!(started.elapsed() < Duration::from_secs(2), "must fail fast");
    assert!(observed_waits(&dl).is_empty());
    let events = log.events();
    assert_eq!(events.len(), 1, "one request, one event: {events:?}");
    assert_outcome(only_outcome(&events), "permanent_error", 0, None, None);
}

/// Row 6: WAF — the existing WARN plus a `waf_blocked` outcome.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_waf_emits_waf_blocked_outcome() {
    ensure_waf_inspector();
    let (server, dl, url) = fixture_with_timeout(2, 10, 50).await;
    mount_waf_challenge(&server).await;

    let (log, _guard) = capture_layer();
    let err = dl.fetch(&url).await.expect_err("WAF must surface");
    assert!(
        matches!(err, DownloadError::WafChallenge(_)),
        "expected WafChallenge, got {err:?}"
    );
    let events = log.events();
    assert_eq!(events.len(), 2, "the WARN plus the outcome: {events:?}");
    assert_eq!(events[0].message, MSG_WAF);
    assert_eq!(events[0].status, Some(403));
    assert_outcome(only_outcome(&events), "waf_blocked", 0, Some(403), None);
    assert_eq!(received_count(&server).await, 1);
    assert!(observed_waits(&dl).is_empty());
}

/// Row 7: the rotated recovery is marked `ua_rotated` on ITS outcome —
/// the marker belongs to the rotated request, not to the fetch.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_rotated_recovery_marks_the_rotated_outcome() {
    let (server, dl, url) = fixture_default().await;
    mount_first_attempt_then_distinct_ua(
        &server,
        403,
        ResponseTemplate::new(200).set_body_string("<html>rotated</html>"),
    )
    .await;

    let (log, _guard) = capture_layer();
    dl.fetch(&url).await.expect("the rotation recovers");
    let events = log.events();
    assert_eq!(events.len(), 2, "two requests, two events: {events:?}");
    assert_eq!(events[0].message, MSG_RETRY_ROTATION);
    assert_eq!(events[0].status, Some(403));
    assert_eq!(
        events[0].ua_rotated, None,
        "the original request is not the rotated one"
    );
    assert_outcome(only_outcome(&events), "success", 0, Some(200), Some(true));
    assert_eq!(received_count(&server).await, 2);
    assert!(observed_waits(&dl).is_empty());
}

/// S6 guard (#3490): a 1-entry pool whose sole entry equals the current
/// effective UA has NO distinct rotation candidate — the 403 costs
/// exactly ONE request, emits NO rotation WARN (the old unconditional
/// WARN announced a retry that never ran), and ends terminal 403.
/// The override pool is what makes this reachable through the real
/// fetch path; production's canonical pool always has distinct entries.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn single_entry_pool_makes_no_retry_and_no_rotation_warn_on_403() {
    let server = MockServer::start().await;
    mount_get(&server, ResponseTemplate::new(403)).await;
    let current = test_downloader().effective_ua(None).to_string();
    let dl = test_downloader_with_rotation_pool(vec![current]);
    let url: Url = server.uri().parse().unwrap();
    let (log, _guard) = capture_layer();
    let err = dl
        .fetch(&url)
        .await
        .expect_err("no distinct UA: 403 is terminal");
    assert!(
        matches!(err, DownloadError::Http { status: 403, .. }),
        "expected terminal Http 403, got: {err:?}"
    );
    assert_eq!(received_count(&server).await, 1, "zero duplicate requests");
    let events = log.events();
    assert!(
        !events.iter().any(|e| e.message == MSG_RETRY_ROTATION),
        "no rotation WARN without a distinct UA: {events:?}"
    );
    assert_outcome(only_outcome(&events), "terminal", 0, Some(403), None);
}
