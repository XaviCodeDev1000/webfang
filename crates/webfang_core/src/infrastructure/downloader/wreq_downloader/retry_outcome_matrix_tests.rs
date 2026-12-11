//! #3313 PR-1a — RED outcome matrix for `WreqDownloader::fetch_inner`.
//!
//! Typed capture (the `retry_after_loop_tests` WarnLayer pattern, widened
//! to every classified message): each scenario asserts that EVERY logical
//! request emitted exactly one classified event — a retry-class WARN when
//! another request followed, the single `attempt outcome` when none did —
//! and nothing else. Written before the GREEN commit, so the assertions
//! that fail today fail for the missing/wrong event, never for compilation.
//! Behaviour (hits/waits/variants) is pinned separately in
//! `retry_characterization_tests`; tail rows live in
//! `retry_outcome_matrix_tail_tests`, which imports the capture harness here.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio_util::sync::CancellationToken;
use tracing_subscriber::layer::SubscriberExt;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::test_support::{
    received_count, test_downloader, test_downloader_with_backoff, test_downloader_with_timeout,
};
use super::wiremock_fetch_tests::RawHeaderEquals;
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

// Install the real WAF inspector on first test access (#996). Idempotent.
pub(super) fn ensure_waf_inspector() {
    use crate::domain::waf::set_waf_inspector;
    use crate::infrastructure::http::waf_engine::WafInspector;
    use std::sync::OnceLock;
    static INIT: OnceLock<()> = OnceLock::new();
    INIT.get_or_init(|| {
        set_waf_inspector(Arc::new(WafInspector) as Arc<dyn crate::domain::waf::WafInspectorPort>);
    });
}

/// Row 1: zero requests, zero events (the invariant's declared exception).
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_entry_cancelled_fetch_emits_no_event() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;
    let cancel = CancellationToken::new();
    cancel.cancel();
    let dl = test_downloader_with_timeout(2, 10, 50).with_cancel_token(cancel);
    let url: Url = server.uri().parse().unwrap();

    let (log, _guard) = capture_layer();
    let err = dl.fetch(&url).await.expect_err("entry-cancelled fetch");
    assert!(matches!(err, DownloadError::Cancelled), "got {err:?}");
    assert_eq!(received_count(&server).await, 0);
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
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_string("<html>ok</html>"))
        .mount(&server)
        .await;
    let dl = test_downloader_with_backoff(2, 10, 50);
    let url: Url = server.uri().parse().unwrap();

    let (log, _guard) = capture_layer();
    dl.fetch(&url).await.expect("200 recovers");
    let events = log.events();
    assert_eq!(events.len(), 1, "one request, one event: {events:?}");
    let outcome = only_outcome(&events);
    assert_eq!(outcome.outcome.as_deref(), Some("success"));
    assert_eq!(outcome.attempt, Some(0));
    assert_eq!(outcome.status, Some(200));
    assert_eq!(outcome.ua_rotated, None, "not rotated: field omitted");
}

/// Row 3: transport retry WARN first (now carrying the slept delay), the
/// recovery's outcome second.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_transport_retry_emits_warn_with_delay_then_success() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/slow"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_string("late")
                .set_delay(Duration::from_millis(1500)),
        )
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/slow"))
        .respond_with(ResponseTemplate::new(200).set_body_string("fast"))
        .mount(&server)
        .await;
    let dl = test_downloader_with_timeout(2, 10, 50);
    let url: Url = format!("{}/slow", server.uri()).parse().unwrap();

    let (log, _guard) = capture_layer();
    dl.fetch(&url).await.expect("the retry recovers");
    let events = log.events();
    assert_eq!(events.len(), 2, "two requests, two events: {events:?}");
    assert_eq!(events[0].message, MSG_RETRY_TRANSPORT);
    assert_eq!(events[0].attempt, Some(0));
    assert_eq!(
        events[0].status, None,
        "a transport failure has no response"
    );
    assert_eq!(events[0].delay_ms, Some(10), "the backoff actually slept");
    assert_eq!(events[1].message, MSG_OUTCOME);
    assert_eq!(events[1].outcome.as_deref(), Some("success"));
    assert_eq!(events[1].attempt, Some(1));
    assert_eq!(events[1].status, Some(200));
}

/// Rows 4/15: transport forever — two retry WARNs, then a `transport_error`
/// outcome with NO status (the dial that ends the ladder got no response).
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_transport_exhaustion_emits_transport_error_without_status() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/slow"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_string("late")
                .set_delay(Duration::from_millis(1500)),
        )
        .mount(&server)
        .await;
    let dl = test_downloader_with_timeout(2, 10, 50);
    let url: Url = format!("{}/slow", server.uri()).parse().unwrap();

    let (log, _guard) = capture_layer();
    dl.fetch(&url)
        .await
        .expect_err("transport forever exhausts");
    let events = log.events();
    assert_eq!(events.len(), 3, "three requests, three events: {events:?}");
    assert_eq!(events[0].message, MSG_RETRY_TRANSPORT);
    assert_eq!(events[0].delay_ms, Some(10));
    assert_eq!(events[1].message, MSG_RETRY_TRANSPORT);
    assert_eq!(events[1].attempt, Some(1));
    assert_eq!(events[1].delay_ms, Some(20));
    let outcome = only_outcome(&events);
    assert_eq!(outcome.outcome.as_deref(), Some("transport_error"));
    assert_eq!(outcome.attempt, Some(2));
    assert_eq!(
        outcome.status, None,
        "no response was ever received: omit, never 0"
    );
}

/// Row 5a: a permanent failure is an outcome, not silence.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_permanent_failure_emits_permanent_error() {
    let dl = test_downloader_with_timeout(3, 10, 50);
    let url = Url::parse("ftp://example.com/x").expect("parseable scheme");

    let (log, _guard) = capture_layer();
    let err = dl.fetch(&url).await.expect_err("ftp must fail");
    assert!(matches!(err, DownloadError::InvalidUrl(_)), "got {err:?}");
    let events = log.events();
    assert_eq!(events.len(), 1, "one request, one event: {events:?}");
    let outcome = only_outcome(&events);
    assert_eq!(outcome.outcome.as_deref(), Some("permanent_error"));
    assert_eq!(outcome.attempt, Some(0));
    assert_eq!(outcome.status, None);
}

/// Row 6: WAF — the existing WARN plus a `waf_blocked` outcome.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_waf_emits_waf_blocked_outcome() {
    ensure_waf_inspector();
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(403)
                .insert_header("cf-mitigated", "challenge")
                .insert_header("server", "cloudflare")
                .insert_header("content-type", "text/html; charset=utf-8")
                .set_body_string(
                    r#"<html><head><title>Just a moment...</title></head><body><form id="challenge-form">Checking your browser before accessing this site.</form></body></html>"#,
                ),
        )
        .mount(&server)
        .await;
    let dl = test_downloader_with_timeout(2, 10, 50);
    let url: Url = server.uri().parse().unwrap();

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
    let outcome = only_outcome(&events);
    assert_eq!(outcome.outcome.as_deref(), Some("waf_blocked"));
    assert_eq!(outcome.attempt, Some(0));
    assert_eq!(outcome.status, Some(403));
    assert_eq!(outcome.ua_rotated, None);
}

/// Row 7: the rotated recovery is marked `ua_rotated` on ITS outcome —
/// the marker belongs to the rotated request, not to the fetch.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn matrix_rotated_recovery_marks_the_rotated_outcome() {
    let server = MockServer::start().await;
    let pool_agent = UserAgentCache::fallback_agents().swap_remove(1);
    Mock::given(method("GET"))
        .and(path("/"))
        .respond_with(ResponseTemplate::new(403))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/"))
        .and(RawHeaderEquals {
            name: "user-agent",
            value: pool_agent,
        })
        .respond_with(ResponseTemplate::new(200).set_body_string("<html>rotated</html>"))
        .expect(1)
        .mount(&server)
        .await;
    let dl = test_downloader();
    let url: Url = server.uri().parse().unwrap();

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
    let outcome = only_outcome(&events);
    assert_eq!(outcome.outcome.as_deref(), Some("success"));
    assert_eq!(outcome.attempt, Some(0));
    assert_eq!(outcome.status, Some(200));
    assert_eq!(
        outcome.ua_rotated,
        Some(true),
        "this request IS the rotated dial"
    );
}
