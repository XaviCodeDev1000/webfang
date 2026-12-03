#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

//! The MCP cookie-jar scope rejection is a WARN — pinned (#3129 decision 4).
//!
//! `resolve_scope` fails open by contract (the server has no argv to fail on)
//! and REPORTS the rejection through the structured event
//! `mcp_cookie_jar_scope_value_rejected`. Nothing is silent to fix there —
//! what was missing is the guard that keeps it that way: this pin fails the
//! build if the event is downgraded to `debug!` or dropped, the exact
//! degradation the lane dossier names.
//!
//! The subject is the REAL composition root: `build_container` applies the
//! configured scope for both transports, so the events below are the ones an
//! operator's JSONL actually carries — not a test double's. Each event is
//! compared with the scope the container was actually built with
//! (`Container::cookie_jar_scope()`, the same value the facade's `jar_for`
//! selects the jar from), never with a literal restated in the test: an event
//! that disagrees with the applied scope is invisible to a literal pin.

mod common;

use std::sync::{Arc, Mutex};
use webfang_core::domain::JarScope;

use tracing::Subscriber;
use tracing_subscriber::layer::SubscriberExt;
use webfang_mcp::mcp_server::build_container;
use webfang_test_utils::EnvGuard;

/// The rejection event's name, restated as a literal: this file pins the
/// EVENT, so the literal name is the thing under test.
const REJECTED_EVENT: &str = "mcp_cookie_jar_scope_value_rejected";
/// The companion event naming the effective scope at startup.
const RESOLVED_EVENT: &str = "mcp_cookie_jar_scope_resolved";

/// One captured tracing event: level + the message field's text.
#[derive(Clone)]
struct CapturedEvent {
    level: tracing::Level,
    text: String,
}

/// A `tracing` layer that records every event's level and message into the
/// shared buffer — the smallest possible capture, no new dependency.
struct CaptureLayer(Arc<Mutex<Vec<CapturedEvent>>>);

struct MessageVisitor(String);

impl tracing::field::Visit for MessageVisitor {
    fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.0.push_str(&format!("{value:?}"));
        } else {
            self.0.push_str(&format!(" {}={:?}", field.name(), value));
        }
    }

    fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
        self.0.push_str(&format!(" {}={value:?}", field.name()));
    }
}

impl<S: Subscriber> tracing_subscriber::Layer<S> for CaptureLayer {
    fn on_event(
        &self,
        event: &tracing::Event<'_>,
        _ctx: tracing_subscriber::layer::Context<'_, S>,
    ) {
        let mut visitor = MessageVisitor(String::new());
        event.record(&mut visitor);
        self.0
            .lock()
            .expect("the capture buffer's mutex cannot be poisoned mid-test")
            .push(CapturedEvent {
                level: *event.metadata().level(),
                text: visitor.0,
            });
    }
}

/// Install the capture layer as this thread's default subscriber and run
/// `body`, returning its output alongside everything the composition root
/// emitted.
///
/// The body's output is the container's APPLIED scope, so each assertion below
/// compares two independently produced facts — the logged field and the value
/// the server really runs with — instead of restating one of them.
///
/// `set_default` is thread-local and `#[tokio::test]` runs a current-thread
/// runtime, so every event `body` emits lands in the buffer.
fn capture_events<T>(body: impl std::future::Future<Output = T>) -> (T, Vec<CapturedEvent>) {
    let buffer = Arc::new(Mutex::new(Vec::new()));
    let layer = CaptureLayer(Arc::clone(&buffer));
    let guard = tracing::subscriber::set_default(tracing_subscriber::registry().with(layer));
    let observed = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the test runtime builds")
        .block_on(body);
    drop(guard);
    let captured = buffer.lock().expect("capture mutex").clone();
    (observed, captured)
}

/// An unknown `WEBFANG_COOKIE_JAR_SCOPE` keeps the default AND names the
/// reason — at WARN. Downgrading the level (or dropping the event) turns a
/// silently-ignored operator setting into the default the dossier calls the
/// worse outcome; this pin is what makes that a build failure, not a
/// judgement call.
#[test]
fn a_rejected_scope_value_is_reported_at_warn() {
    let _guard = EnvGuard::with(&[("WEBFANG_COOKIE_JAR_SCOPE", "bogus-scope")]);
    let (applied, events) = capture_events(async {
        build_container()
            .await
            .expect("the container boots with an unparseable scope value")
            .cookie_jar_scope()
    });

    // The fail-open contract: the default scope is what the server runs with,
    // whatever the env said. This is the value the facade's `jar_for` selects
    // the jar from, so it is the fact the logged fallback must match.
    assert_eq!(
        applied,
        JarScope::default(),
        "a rejected value must fall back to the default scope"
    );

    let rejected = events
        .iter()
        .find(|event| event.text.contains(REJECTED_EVENT))
        .unwrap_or_else(|| {
            panic!(
                "the {REJECTED_EVENT} event must be emitted; got: {:?}",
                events.iter().map(|e| e.text.as_str()).collect::<Vec<_>>()
            )
        });
    assert_eq!(
        rejected.level,
        tracing::Level::WARN,
        "the rejection must stay a warn — this pin exists so downgrading it \
         to debug fails the build"
    );
    assert!(
        rejected.text.contains("bogus-scope"),
        "the rejection must name the offending value, got: {}",
        rejected.text
    );
    assert!(
        rejected.text.contains(&format!("fallback={applied}")),
        "the reported fallback must be the scope the container actually applies \
         ({applied}); a rejection event naming a different scope than \
         `cookie_jar_scope()` is exactly the bug this pin catches, got: {}",
        rejected.text
    );
}

/// The companion startup event names the effective scope at INFO. With no
/// configured value there is nothing rejected — the negative control for the
/// pin above.
#[test]
fn the_resolved_event_is_info_and_a_clean_env_rejects_nothing() {
    let _guard = EnvGuard::clean(&["WEBFANG_COOKIE_JAR_SCOPE"]);
    let (applied, events) = capture_events(async {
        build_container()
            .await
            .expect("the container boots with no scope configured")
            .cookie_jar_scope()
    });

    assert_eq!(
        applied,
        JarScope::default(),
        "an absent value must resolve to the default scope"
    );

    let resolved = events
        .iter()
        .find(|event| event.text.contains(RESOLVED_EVENT))
        .unwrap_or_else(|| panic!("the {RESOLVED_EVENT} event must be emitted"));
    assert_eq!(
        resolved.level,
        tracing::Level::INFO,
        "the resolution naming the effective scope is an info event"
    );
    assert!(
        resolved
            .text
            .contains(&format!("cookie_jar_scope={applied}")),
        "the resolution must name the scope the container actually applies \
         ({applied}); an event naming a different scope than \
         `cookie_jar_scope()` is exactly the bug this pin catches, got: {}",
        resolved.text
    );
    assert!(
        !events
            .iter()
            .any(|event| event.text.contains(REJECTED_EVENT)),
        "an absent value must not produce a rejection event"
    );
}
