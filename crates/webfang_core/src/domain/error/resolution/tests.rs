use super::*;
use crate::domain::error::cause::NetworkCause;
use std::time::Instant;

async fn scope_attempt<F>(token: AttemptToken, attempt: F) -> F::Output
where
    F: std::future::Future,
{
    attempt_token::CURRENT_ATTEMPT.scope(token, attempt).await
}

async fn begin_in<'a>(
    tracker: &'a ResolutionTracker,
    host: &str,
    token: AttemptToken,
) -> ResolutionGuard<'a> {
    scope_attempt(token, async { tracker.begin(host) }).await
}

async fn finish_in(tracker: &ResolutionTracker, host: &str, token: AttemptToken, succeeded: bool) {
    scope_attempt(token, async {
        let mut mark = tracker.begin(host);
        mark.finished(succeeded);
    })
    .await;
}

async fn state_in(tracker: &ResolutionTracker, host: &str, token: AttemptToken) -> ResolutionState {
    scope_attempt(token, async { tracker.state(host, Instant::now()) }).await
}

#[test]
fn attempt_tokens_are_process_scoped_and_comparable() {
    let token = AttemptToken::new();
    let copied = token;
    assert_eq!(token, copied);
    assert_ne!(token, AttemptToken::new());
    assert!(format!("{token:?}").contains("AttemptToken"));
}

#[tokio::test]
async fn own_unfinished_resolution_is_this_request() {
    let tracker = ResolutionTracker::default();
    let token = AttemptToken::new();
    scope_attempt(token, async {
        let request_started = Instant::now();
        let _mark = tracker.begin("example.test");
        assert_eq!(
            tracker.state("example.test", request_started),
            ResolutionState::ThisRequest
        );
    })
    .await;
}

#[tokio::test]
async fn an_abandoned_own_resolution_remains_this_request() {
    let tracker = ResolutionTracker::default();
    let token = AttemptToken::new();
    scope_attempt(token, async {
        let mark = tracker.begin("example.test");
        drop(mark);
        assert_eq!(
            tracker.state("example.test", Instant::now()),
            ResolutionState::ThisRequest
        );
    })
    .await;
}

#[tokio::test]
async fn own_successful_resolution_preserves_the_classifier_cause() {
    let tracker = ResolutionTracker::default();
    let token = AttemptToken::new();
    finish_in(&tracker, "example.test", token, true).await;
    assert_eq!(
        state_in(&tracker, "example.test", token).await,
        ResolutionState::None
    );
    assert_eq!(tracker.unfinished_marks("example.test"), 0);
    assert_eq!(tracker.resolved_marks("example.test"), 1);
}

#[tokio::test]
async fn foreign_unfinished_resolution_is_other_request() {
    let tracker = ResolutionTracker::default();
    let _foreign = begin_in(&tracker, "example.test", AttemptToken::new()).await;
    assert_eq!(
        state_in(&tracker, "example.test", AttemptToken::new()).await,
        ResolutionState::OtherRequest
    );
}

#[test]
fn unscoped_resolution_evidence_degrades_to_unknown() {
    let tracker = ResolutionTracker::default();
    let _mark = tracker.begin("example.test");
    assert_eq!(
        tracker.state("example.test", Instant::now()),
        ResolutionState::OtherRequest
    );
}

#[tokio::test]
async fn foreign_success_does_not_veto_own_unfinished_resolution() {
    let tracker = ResolutionTracker::default();
    finish_in(&tracker, "example.test", AttemptToken::new(), true).await;
    let own = AttemptToken::new();
    let _unfinished = begin_in(&tracker, "example.test", own).await;
    assert_eq!(
        state_in(&tracker, "example.test", own).await,
        ResolutionState::ThisRequest
    );
}

#[tokio::test]
async fn own_success_outranks_a_foreign_unfinished_resolution() {
    let tracker = ResolutionTracker::default();
    let own = AttemptToken::new();
    finish_in(&tracker, "example.test", own, true).await;
    let _foreign = begin_in(&tracker, "example.test", AttemptToken::new()).await;
    assert_eq!(
        state_in(&tracker, "example.test", own).await,
        ResolutionState::None
    );
}

#[tokio::test]
async fn foreign_success_alone_does_not_change_the_classifier_cause() {
    let tracker = ResolutionTracker::default();
    finish_in(&tracker, "example.test", AttemptToken::new(), true).await;
    assert_eq!(
        state_in(&tracker, "example.test", AttemptToken::new()).await,
        ResolutionState::None
    );
}

#[tokio::test]
async fn a_failed_resolution_leaves_no_success_or_unfinished_mark() {
    let tracker = ResolutionTracker::default();
    let token = AttemptToken::new();
    finish_in(&tracker, "example.test", token, false).await;
    assert_eq!(
        state_in(&tracker, "example.test", token).await,
        ResolutionState::None
    );
    assert_eq!(tracker.resolved_marks("example.test"), 0);
}

#[test]
fn a_host_without_marks_has_no_resolution_evidence() {
    let tracker = ResolutionTracker::default();
    assert_eq!(
        tracker.state("absent.test", Instant::now()),
        ResolutionState::None
    );
}

#[test]
fn the_tracker_does_not_grow_without_bound() {
    let tracker = ResolutionTracker::default();
    for index in 0..(MAX_TRACKED_HOSTS * 4) {
        let _mark = tracker.begin(&format!("host-{index}.test"));
    }
    assert!(
        tracker.tracked_hosts() <= MAX_TRACKED_HOSTS,
        "the tracker must stay bounded, it holds {} hosts",
        tracker.tracked_hosts()
    );
}

#[test]
fn the_unfinished_marks_of_one_host_are_bounded() {
    let tracker = ResolutionTracker::default();
    for _ in 0..(MAX_MARKS_PER_HOST * 3) {
        let _mark = tracker.begin("example.test");
    }
    assert_eq!(tracker.unfinished_marks("example.test"), MAX_MARKS_PER_HOST);
}

#[tokio::test]
async fn the_resolved_marks_of_one_host_are_bounded() {
    let tracker = ResolutionTracker::default();
    for _ in 0..(MAX_RESOLVED_PER_HOST * 3) {
        finish_in(&tracker, "example.test", AttemptToken::new(), true).await;
    }
    assert_eq!(
        tracker.resolved_marks("example.test"),
        MAX_RESOLVED_PER_HOST
    );
}

#[tokio::test]
async fn an_expired_unfinished_mark_is_no_longer_evidence() {
    let tracker = ResolutionTracker::with_ttl(std::time::Duration::ZERO);
    let token = AttemptToken::new();
    let _mark = begin_in(&tracker, "example.test", token).await;
    assert_eq!(
        state_in(&tracker, "example.test", token).await,
        ResolutionState::None
    );
}

#[tokio::test]
async fn expired_resolved_marks_are_dropped() {
    let tracker = ResolutionTracker::with_ttl(std::time::Duration::ZERO);
    let token = AttemptToken::new();
    finish_in(&tracker, "example.test", token, true).await;
    assert_eq!(tracker.resolved_marks("example.test"), 0);
    assert_eq!(
        state_in(&tracker, "example.test", token).await,
        ResolutionState::None
    );
}

#[tokio::test]
async fn the_refinement_turns_only_the_own_connect_timeout_into_a_dns_failure() {
    let host = "webfang-taxonomy-probe.test";
    scope_attempt(AttemptToken::new(), async {
        let tracker = resolution_tracker();
        let request_started = Instant::now();
        let _mark = tracker.begin(host);
        assert_eq!(
            refine_connect_cause(NetworkCause::ConnectTimeout, host, request_started, true,),
            NetworkCause::DnsResolution
        );
        assert_eq!(
            refine_connect_cause(NetworkCause::ConnectRefused, host, request_started, true,),
            NetworkCause::ConnectRefused
        );
    })
    .await;
}

#[tokio::test]
async fn a_poisoned_mark_mutex_still_records_reads_and_clears_marks() {
    let tracker = ResolutionTracker::default();
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = tracker
                .marks
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            panic!("poison the local tracker's mark mutex");
        }))
        .is_err(),
        "the closure must panic to poison the mutex"
    );
    assert!(tracker.marks.is_poisoned());

    let token = AttemptToken::new();
    let _mark = begin_in(&tracker, "poisoned.test", token).await;
    assert_eq!(tracker.unfinished_marks("poisoned.test"), 1);
    assert_eq!(
        state_in(&tracker, "poisoned.test", token).await,
        ResolutionState::ThisRequest
    );

    finish_in(&tracker, "poisoned-finish.test", AttemptToken::new(), true).await;
    assert_eq!(tracker.unfinished_marks("poisoned-finish.test"), 0);
    assert_eq!(tracker.resolved_marks("poisoned-finish.test"), 1);
}
