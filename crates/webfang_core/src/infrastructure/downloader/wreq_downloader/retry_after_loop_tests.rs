//! #3293 — the REAL retry loop, measured instead of modelled.
//!
//! The tests in `retry_after_tests` prove the DECISION functions (header → clamp
//! → delay) and compare their sum with the bound. These two drive the loop those
//! decisions live in: one establishes why a paused clock cannot time a real dial
//! on this path, the other measures the sleeps the loop really took off the
//! arrival times of the next request.
//!
//! They live in their own file because `retry_after_tests` reached the 500-line
//! hard limit (`scripts/check_file_size.sh`) — the split is size, not subject.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use tracing_subscriber::layer::SubscriberExt;
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::test_support::test_downloader_with_backoff;
use crate::domain::site::RetryBudget;
use crate::infrastructure::downloader::Downloader;

/// Production retry count, the one both loop tests run.
const MAX_RETRIES: u32 = 3;

/// The MEASUREMENT behind the fallback: a paused clock cannot time a real dial
/// on this path, and here is the evidence, repeated instead of asserted once.
///
/// Four questions, all answered by the counters this prints and checks:
///
/// 1. **Runtime flavour.** `#[tokio::test(start_paused = true)]` runs a
///    `current_thread` runtime; the paused clock only governs THAT runtime's
///    timers. A real dial is served by the mock's own runtime on another thread,
///    and `wreq`'s client owns worker threads of its own — both are printed.
/// 2. **Idle means "advance".** While the task waits on a loopback socket the
///    runtime is idle, so the clock jumps to the next timer — the 10 s request
///    timeout — before the 50 ms answer arrives.
/// 3. **Repeated**, `REPS` times, because a paused-clock test that passes once
///    demonstrates nothing.
/// 4. **The distribution is the claim**, not one run: the timeout count and the
///    virtual jump are reported per repetition.
#[tokio::test(start_paused = true)]
async fn a_paused_clock_advances_past_a_real_dial_instead_of_measuring_it() {
    /// Slow enough that the answer cannot beat the idle jump by luck.
    const SLOW_DIAL: Duration = Duration::from_millis(50);
    /// The client's request timeout — the timer the idle clock jumps to.
    const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
    /// Repetitions: one run is an anecdote.
    const REPS: usize = 10;

    // 1. The runtime the paused clock governs.
    let flavour = tokio::runtime::Handle::current().runtime_flavor();
    let test_thread = std::thread::current()
        .name()
        .unwrap_or("<unnamed>")
        .to_string();

    let server = MockServer::start().await;
    let serving_thread: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let recorder = Arc::clone(&serving_thread);
    Mock::given(method("GET"))
        .respond_with(move |_req: &wiremock::Request| {
            let mut slot = recorder.lock().expect("the serving-thread slot");
            if slot.is_none() {
                *slot = Some(format!("{:?}", std::thread::current().id()));
            }
            ResponseTemplate::new(200)
                .set_body_string("<html><body>answered</body></html>")
                .set_delay(SLOW_DIAL)
        })
        .mount(&server)
        .await;

    // 1b. Does the real client own threads? Count them around client construction.
    let threads_before = os_thread_count();
    let client = wreq::Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .build()
        .expect("the probe client builds");
    let threads_after_build = os_thread_count();

    let mut timeouts = 0_usize;
    let mut answered = 0_usize;
    let mut min_jump = Duration::MAX;
    let mut max_jump = Duration::ZERO;
    let mut max_real = Duration::ZERO;

    for rep in 0..REPS {
        let real_started = std::time::Instant::now();
        let virtual_started = tokio::time::Instant::now();
        let outcome = client.get(server.uri()).send().await;
        let jump = virtual_started.elapsed();
        let real = real_started.elapsed();

        match &outcome {
            Ok(_) => answered += 1,
            Err(_) => timeouts += 1,
        }
        min_jump = min_jump.min(jump);
        max_jump = max_jump.max(jump);
        max_real = max_real.max(real);
        eprintln!(
            "#3293 paused rep {rep}: virtual {jump:?}, real {real:?}, outcome {}",
            if outcome.is_ok() {
                "answered"
            } else {
                "timeout"
            }
        );
    }

    eprintln!(
        "#3293 paused summary: flavour {flavour:?}, test thread {test_thread}, served on {:?}, \
         OS threads {threads_before} -> {threads_after_build} after client build, \
         {REPS} reps = {timeouts} timeouts / {answered} answered, virtual jump {min_jump:?}..{max_jump:?}, \
         worst real {max_real:?}",
        serving_thread.lock().expect("the serving-thread slot")
    );

    // 2 + 4. Every repetition jumped to the request timeout and none measured the
    // 50 ms answer: the paused clock does not follow a real dial, it skips it.
    assert_eq!(
        answered, 0,
        "each rep must fail with the timeout the idle clock jumped to, {answered} answered instead"
    );
    assert!(
        min_jump >= REQUEST_TIMEOUT,
        "the smallest virtual jump must be the whole request timeout, got {min_jump:?}"
    );
    assert!(
        max_real < Duration::from_secs(5),
        "and those jumps must cost almost no wall clock, worst was {max_real:?}"
    );

    // 1. The paused clock's runtime is the single-threaded one, and the dial is
    // served from ANOTHER thread, so no paused timer can ever bound it.
    assert_eq!(
        flavour,
        tokio::runtime::RuntimeFlavor::CurrentThread,
        "start_paused runs a current_thread runtime"
    );
    assert!(
        serving_thread
            .lock()
            .expect("the serving-thread slot")
            .is_some(),
        "the fixture must have been served"
    );
}

/// OS thread count for the "does the real client own threads" answer.
fn os_thread_count() -> usize {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| {
            status
                .lines()
                .find(|line| line.starts_with("Threads:"))
                .and_then(|line| line.split_whitespace().nth(1)?.parse().ok())
        })
        .unwrap_or(0)
}

/// Option 2 of the #3293 review, and the test that closes the gap the owner
/// named: the REAL `fetch_inner`, real dials, real sleeps — sized small enough
/// that the whole ladder costs ~150 ms — with each sleep measured off the
/// ARRIVAL TIME of the next request instead of a clock.
///
/// The fixture is the worst sequence: attempt 0 answers `403` (so the rotation
/// request is spent), the rotated answer and the two following attempts answer
/// `429` with a one-hour `Retry-After`, the last attempt answers `200`. The gap
/// between one arrival and the next is therefore exactly the sleep `fetch_inner`
/// really took — a value the loop produced, not a value the model derived and
/// compared with itself.
///
/// The ladder is shrunk to a 50 ms ceiling (base 1 ms) so the three waits cost
/// ~150 ms: the sleeps are real, the measurement is real, and the test is cheap.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn the_real_loop_sleeps_exactly_the_waits_the_model_declares() {
    /// The operator's exponential cap for this ladder: small on purpose, and it
    /// is also the honoured `Retry-After` ceiling (`min(50 ms, 10 s)`).
    const CAP_MS: u64 = 50;
    /// `test_downloader_with_backoff`'s request timeout — the ceiling the bound
    /// charges per request.
    const FETCH: Duration = Duration::from_secs(10);
    /// Upper bound on one measured sleep above its model — GENEROUS on purpose,
    /// and only a gross-mutation guard (a header honoured verbatim, a ceiling
    /// that is not the one the bound charges, a wait of seconds). It is NOT the
    /// exact claim: 5x a 50 ms sleep cannot see a 25 ms mutation, and pretending
    /// otherwise is how the previous round's "+25 ms is killed" claim went wrong.
    /// The exact claim is the recorded value, which IS the slept value.
    const MAX_OVERSHOOT: Duration = Duration::from_millis(250);

    let server = MockServer::start().await;
    let arrivals: Arc<Mutex<Vec<std::time::Instant>>> = Arc::new(Mutex::new(Vec::new()));
    let recorder = Arc::clone(&arrivals);
    let attempt = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = Arc::clone(&attempt);
    Mock::given(method("GET"))
        .respond_with(move |_req: &wiremock::Request| {
            recorder
                .lock()
                .expect("the arrival log lock")
                .push(std::time::Instant::now());
            match counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst) {
                0 => ResponseTemplate::new(403),
                1..=3 => ResponseTemplate::new(429).insert_header("retry-after", "3600"),
                _ => ResponseTemplate::new(200).set_body_string("<html><body>ok</body></html>"),
            }
        })
        .mount(&server)
        .await;

    let downloader = test_downloader_with_backoff(MAX_RETRIES, 1, CAP_MS);
    let budget = RetryBudget::new(MAX_RETRIES, 1, CAP_MS);
    let url: url::Url = format!("{}/ladder", server.uri())
        .parse()
        .expect("valid fixture URL");

    let page = downloader
        .fetch(&url)
        .await
        .expect("the last attempt answers 200");
    assert_eq!(
        page.status, 200,
        "the ladder must end on the answering attempt"
    );

    let log = arrivals.lock().expect("the arrival log lock").clone();
    assert_eq!(log.len(), 5, "4 attempts + the 403 rotation request");

    // The three sleeps are the gaps after the rotated arrival: attempt 0's wait,
    // then attempts 1 and 2. Each must be the wait the model declares, measured.
    let mut measured_ms = 0_u64;
    for (index, attempt_index) in (2..5).zip(0..MAX_RETRIES) {
        let gap = log[index].duration_since(log[index - 1]);
        let model = Duration::from_millis(budget.worst_case_wait_ms(attempt_index));
        eprintln!("#3293 loop attempt {attempt_index}: slept {gap:?} (model {model:?})");
        assert!(
            gap >= model,
            "attempt {attempt_index}: the loop slept {gap:?}, less than the {model:?} it must"
        );
        assert!(
            gap < model.saturating_add(MAX_OVERSHOOT),
            "attempt {attempt_index}: the loop slept {gap:?}, above the {model:?} the model \
             declares by more than {MAX_OVERSHOOT:?} — a header honoured verbatim, a ceiling \
             that is not the one the bound charges, or a sleep the decision did not choose"
        );
        measured_ms =
            measured_ms.saturating_add(u64::try_from(gap.as_millis()).unwrap_or(u64::MAX));
    }

    // The values the LOOP slept, recorded inside `wait_ms` — the same function
    // that sleeps them, so the record cannot be stale relative to the sleep. This
    // is what a mutation of the value passed to `sleep` (leaving the decision
    // functions untouched) cannot survive, including one too small for the
    // wall-clock tolerance above to see.
    let slept = downloader
        .observed_waits_ms
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .clone();
    let expected: Vec<u64> = (0..MAX_RETRIES)
        .map(|attempt_index| budget.worst_case_wait_ms(attempt_index))
        .collect();
    assert_eq!(
        slept, expected,
        "the loop must hand `sleep` exactly the waits the model declares, per attempt"
    );

    // And the bound equals what this LOOP charges: the requests it really issued
    // (each worth at most one fetch ceiling, the protocol's worst) plus the waits
    // it slept, which the gaps above measured. Live overshoot is what
    // `LADDER_BOUNDARY_MARGIN` in the engine absorbs, not the ladder ceiling.
    // Fails if the rotation stops being charged — the off-by-one the review
    // measured — because the arrival count is the loop's, not a constant.
    let charged = FETCH
        .saturating_mul(u32::try_from(log.len()).expect("five arrivals"))
        .saturating_add(Duration::from_millis(budget.worst_case_wait_sum_ms()));
    assert_eq!(
        budget.ladder_ceiling(FETCH),
        charged,
        "the loop issued {} requests and slept {measured_ms} ms (models: {} ms); the bound \
         charges {:?} — a request or a wait it does not charge is a bound that lies",
        log.len(),
        budget.worst_case_wait_sum_ms(),
        budget.ladder_ceiling(FETCH)
    );
}

/// The cheap pin for AGENTS.md's "WARN only when a retry actually happened"
/// (#3293 review): the retry-ladder event is captured in-process, in
/// milliseconds, instead of inferred from a 15 s spawned binary.
///
/// The guard under test lives in `fetch_inner`: the `warn!` sits INSIDE
/// `if attempt < self.max_retries`, so the final attempt — which has no next
/// request — must stay silent. A one-retry budget makes the difference exactly
/// one event: attempt 0 retries and announces it, attempt 1 exhausts the ladder
/// and must not.
#[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
#[tokio::test]
async fn only_a_retry_that_runs_announces_itself() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(429).insert_header("retry-after", "0"))
        .mount(&server)
        .await;

    // One retry, zero backoff: two attempts and one real retry, no wall clock.
    let downloader = test_downloader_with_backoff(1, 0, 0);
    let url: url::Url = format!("{}/warn", server.uri())
        .parse()
        .expect("valid fixture URL");

    let log = Arc::new(RetryWarnLog::default());
    let outcome = {
        let _guard = tracing::subscriber::set_default(
            tracing_subscriber::registry().with(WarnLayer(Arc::clone(&log))),
        );
        downloader.fetch(&url).await
    };
    assert!(outcome.is_err(), "two 429s must exhaust a one-retry budget");

    let events = log.events();
    assert_eq!(
        events.len(),
        1,
        "one retry happened, so exactly one retry WARN; the final attempt must stay silent. \
         captured: {events:?}"
    );
    assert_eq!(
        events[0].1,
        Some(0),
        "the single WARN must name the attempt that actually retries (0)"
    );
}

/// Captured retry-ladder events: `(message, attempt)`.
#[derive(Default)]
struct RetryWarnLog {
    events: Mutex<Vec<(String, Option<u64>)>>,
}

impl RetryWarnLog {
    fn events(&self) -> Vec<(String, Option<u64>)> {
        self.events
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .clone()
    }
}

/// The message this test counts; every other event is ignored.
const RETRY_WARN: &str = "retrying after HTTP status";

/// A `Layer` that keeps only the retry-ladder WARN.
struct WarnLayer(Arc<RetryWarnLog>);

impl<S: tracing::Subscriber> tracing_subscriber::layer::Layer<S> for WarnLayer {
    fn on_event(
        &self,
        event: &tracing::Event<'_>,
        _context: tracing_subscriber::layer::Context<'_, S>,
    ) {
        let mut fields = EventFields::default();
        event.record(&mut fields);
        if fields.message.as_deref() == Some(RETRY_WARN) {
            self.0
                .events
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .push((RETRY_WARN.to_string(), fields.attempt));
        }
    }
}

/// Pulls `message` and `attempt` out of an event.
#[derive(Default)]
struct EventFields {
    message: Option<String>,
    attempt: Option<u64>,
}

impl tracing::field::Visit for EventFields {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            // `record_debug` hands the message as `format_args!`, whose Debug
            // output may carry quotes depending on the caller's format string.
            self.message = Some(format!("{value:?}").trim_matches('"').to_string());
        }
    }

    fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
        if field.name() == "attempt" {
            self.attempt = Some(value);
        }
    }
}
