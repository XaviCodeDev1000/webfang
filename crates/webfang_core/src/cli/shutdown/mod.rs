//! Process-level graceful shutdown for the CLI pipeline.
//!
//! [`Engine::spawn_signal_handler`](crate::application::crawler::engine) only
//! covers a single in-process crawl. The CLI's batch and scrape paths never
//! reach it, so SIGINT/SIGTERM were ignored and the run kept fetching until it
//! finished — or the operator escalated to SIGKILL and lost every page already
//! captured (#653).
//!
//! [`ShutdownGuard`] installs ONE signal listener for the whole run and exposes
//! a [`CancellationToken`]. The pipeline stages observe the token cooperatively:
//! they stop starting new work, drain what is already in flight, and let the
//! export phase persist it. Cancellation is deliberately NOT a
//! `select!`-and-drop of the work future — dropping it mid-run is exactly the
//! data loss this fixes.

use crate::application::crawler::engine::{TerminationOutcome, TERMINATION_REGISTRATION_REJECTED};
use crate::application::crawler::ports::TerminationWait;
use crate::cli::error::CliExit;
use std::sync::atomic::{AtomicU8, Ordering};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tracing::Instrument;
use tracing::{info, warn};

mod forced_exit;

use forced_exit::wait_for_second_termination_then_force_exit;

/// Owns the run's signal listener and its [`CancellationToken`].
///
/// Dropping the guard fires the token and aborts both listener tasks: in-flight
/// work sees the cancellation cooperatively, and a completed run never leaves
/// a stray signal handler behind. The second task (T7A, #3140) forces the exit
/// when the operator presses a SECOND signal during the drain.
#[derive(Debug)]
pub struct ShutdownGuard {
    token: CancellationToken,
    handle: JoinHandle<()>,
    /// Second-signal listener (T7A, #3140): armed only once the token fired;
    /// a second termination signal then forces the exit. Aborted on Drop.
    forced_exit: JoinHandle<()>,
}

impl ShutdownGuard {
    /// Install the SIGINT/SIGTERM listener for this run.
    #[must_use]
    pub fn install() -> Self {
        let token = CancellationToken::new();
        // Supervised: ShutdownGuard owns the handles and aborts the listener
        // tasks on Drop (see the struct doc above).
        #[allow(clippy::disallowed_methods)]
        let handle = tokio::spawn(wait_for_signal(token.clone()).in_current_span());
        // T7A (#3140): a SECOND termination signal during the drain forces
        // the exit. The second listener registers only after the token fires
        // (see `armed_second_termination`), so it can never observe a replay
        // of the first signal.
        #[allow(clippy::disallowed_methods)]
        let forced_exit = tokio::spawn(
            wait_for_second_termination_then_force_exit(token.clone(), || next_termination_event())
                .in_current_span(),
        );
        Self {
            token,
            handle,
            forced_exit,
        }
    }

    /// Clone of the run's cancellation token.
    #[must_use]
    pub fn token(&self) -> CancellationToken {
        self.token.clone()
    }

    /// Whether a shutdown signal has already been observed.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.token.is_cancelled()
    }
}

impl Drop for ShutdownGuard {
    fn drop(&mut self) {
        // Dropping the guard means the run is over or unwinding. Fire the
        // token FIRST so every cooperative stage stops starting work, then
        // stop the listeners: aborting the listener alone left the pipeline
        // running after the guard (and its owner) were gone (#S13).
        self.token.cancel();
        self.handle.abort();
        self.forced_exit.abort();
    }
}

/// Await the first termination signal, then fire `token`.
///
/// Returns early — without cancelling — if the token is fired by another path
/// (e.g. a nested engine shutdown), so the task never outlives its usefulness.
async fn wait_for_signal(token: CancellationToken) {
    wait_for_signal_from(token, next_termination_event()).await;
}

/// Core of [`wait_for_signal`], with the termination wait injected.
///
/// `event` resolves to the NAME of the termination event, or to `None` when
/// the OS rejected the registration. The decision is the shared one
/// ([`TerminationOutcome`]): a delivered event stops the run, a rejected
/// registration does not (#1835) — the same answer the crawl engine gives.
async fn wait_for_signal_from(token: CancellationToken, mut event: TerminationWait) {
    let signalled = tokio::select! {
        () = token.cancelled() => false,
        name = &mut event => {
            let outcome = TerminationOutcome::from_wait(name);
            match outcome {
                TerminationOutcome::Event(name) => {
                    info!("received {name} — draining in-flight work");
                    record_termination_event(name);
                }
                TerminationOutcome::RegistrationRejected => {
                    warn!(authority = "cli", "{}", TERMINATION_REGISTRATION_REJECTED);
                }
            }
            // #1835: the shared decision — a rejected registration is not a
            // termination event, so the run keeps going and waits for an
            // explicit cancel, exactly like the crawl engine's handler.
            outcome.stops_run()
        },
    };
    if signalled {
        token.cancel();
    }
}

/// The termination event this host can observe, by name — or `None` when the
/// OS rejected the registration.
///
/// Unix: SIGINT + SIGTERM + SIGHUP. SIGHUP joins the set (XP-S-03, #1608):
/// closing the terminal or dropping the connection no longer kills the run
/// abruptly — it drains like SIGINT/SIGTERM. Windows: Ctrl+C/Ctrl+Break plus
/// the console close / logoff / shutdown events `ctrl_c()` never sees
/// (XP-S-02, #1808). A rejected registration must never abort the run:
/// degrade to whatever registered and say so, matching the engine's handler
/// (#509, #1835).
fn next_termination_event() -> TerminationWait {
    #[cfg(unix)]
    {
        Box::pin(wait_for_unix_termination_signal())
    }
    #[cfg(not(unix))]
    {
        Box::pin(crate::infrastructure::platform::first_termination_event())
    }
}

/// Unix signal set: SIGINT + SIGTERM + SIGHUP, degrading per-signal when a
/// registration is rejected (never panic, always say so — #509).
#[cfg(unix)]
async fn wait_for_unix_termination_signal() -> Option<&'static str> {
    use tokio::signal::unix::{signal, SignalKind};

    let mut sigterm = signal(SignalKind::terminate());
    let mut sighup = signal(SignalKind::hangup());
    // LCOV_EXCL_START defensive: signal-registration — the OS rejects a handler only on an invariant break
    if let Err(e) = &sigterm {
        warn!(
            error = %e,
            "SIGTERM handler registration failed — shutdown will only respond to SIGINT"
        );
    }
    if let Err(e) = &sighup {
        warn!(
            error = %e,
            "SIGHUP handler registration failed — closing the terminal will terminate the run"
        );
    }
    // LCOV_EXCL_STOP

    // SIGINT always registers through tokio's `ctrl_c`, so the set is never
    // empty: this wait always ends on a real event.
    let name = first_termination_signal(sigterm.as_mut().ok(), sighup.as_mut().ok()).await;
    Some(name)
}

/// Await the FIRST termination signal among those that registered and
/// return its name (SIGINT always registers via `ctrl_c`).
///
/// A flat `futures::future::select_all` over boxed waits — no nested
/// `select!` arms — keeps this under the #516 complexity ratchet while
/// handling every subset of registered signals uniformly.
#[cfg(unix)]
async fn first_termination_signal(
    sigterm: Option<&mut tokio::signal::unix::Signal>,
    sighup: Option<&mut tokio::signal::unix::Signal>,
) -> &'static str {
    let mut names: Vec<&'static str> = vec!["SIGINT"];
    let mut waits: Vec<std::pin::Pin<Box<dyn futures::Future<Output = ()> + Send>>> =
        vec![Box::pin(async {
            tokio::signal::ctrl_c().await.ok();
        })];
    if let Some(sigterm) = sigterm {
        names.push("SIGTERM");
        waits.push(Box::pin(async move {
            sigterm.recv().await;
        }));
    }
    if let Some(sighup) = sighup {
        names.push("SIGHUP");
        waits.push(Box::pin(async move {
            sighup.recv().await;
        }));
    }
    let (_, index, _) = futures::future::select_all(waits).await;
    names[index]
}

// ---------------------------------------------------------------------------
// Interruption exit contract — D3/#3162: SIGINT 130, SIGTERM 143
// ---------------------------------------------------------------------------

/// Exit 130 — a SIGINT stopped the run (POSIX 128 + 2).
///
/// Declared here, next to the recorder, because the event that selects the code
/// is observed here and `cli/error.rs` sits at its 500-line ratchet ceiling.
/// Callers never hardcode the number: they carry the [`TerminationEvent`] and
/// [`crate::cli::error::CliExit::Interrupted`] maps it.
pub const EXIT_INTERRUPTED_SIGINT: u8 = 130;

/// Exit 143 — a SIGTERM stopped the run (POSIX 128 + 15).
pub const EXIT_INTERRUPTED_SIGTERM: u8 = 143;

/// The operator signal that stopped this run, as the CLI exit mapping needs it.
///
/// SIGHUP is deliberately absent: D3 named only 130 (SIGINT) and 143 (SIGTERM),
/// so a hangup drains like the others and keeps exit 0 — no 129 is invented
/// (S5). The same holds for any name an injected termination source reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminationEvent {
    /// SIGINT (Ctrl+C) — exit 130.
    SigInt,
    /// SIGTERM — exit 143.
    SigTerm,
}

impl TerminationEvent {
    /// Classify a termination-event name, when that name carries a code.
    ///
    /// Accepts the names this module's wait produces (`SIGINT`, `SIGTERM`) plus
    /// Windows' console Ctrl+C event, the SIGINT analogue on the console source
    /// (S5 declares Windows unverified). `SIGHUP` and every other name return
    /// `None`: they have no distinct code of their own.
    #[must_use]
    pub fn from_event_name(name: &str) -> Option<Self> {
        match name {
            "SIGINT" | crate::application::crawler::ports::CTRL_C_EVENT_NAME => Some(Self::SigInt),
            "SIGTERM" => Some(Self::SigTerm),
            _ => None,
        }
    }

    /// The process exit status this event reports.
    #[must_use]
    pub const fn exit_code(self) -> u8 {
        match self {
            Self::SigInt => EXIT_INTERRUPTED_SIGINT,
            Self::SigTerm => EXIT_INTERRUPTED_SIGTERM,
        }
    }
}

/// No termination event was recorded.
const RECORD_NONE: u8 = 0;
/// A SIGINT was recorded.
const RECORD_SIGINT: u8 = 1;
/// A SIGTERM was recorded.
const RECORD_SIGTERM: u8 = 2;

/// The signal recorded for the current run.
///
/// One process delivers one terminating signal, so a single atomic is enough.
/// It is read ONCE ([`take_interrupted_exit`]), which is exactly what keeps two
/// runs in the same process from inheriting each other's code.
static OBSERVED_TERMINATION: AtomicU8 = AtomicU8::new(RECORD_NONE);

/// Record the delivered termination event for the CLI exit mapping.
///
/// First event wins: the first signal is the one that stopped the run, and the
/// listener is aborted as soon as the token fires, so a later signal must not
/// rewrite the reason. A name with no distinct code (SIGHUP, an injected test
/// event) records nothing at all, and the run keeps exit 0.
pub(crate) fn record_termination_event(name: &str) {
    let Some(event) = TerminationEvent::from_event_name(name) else {
        return;
    };
    let record = match event {
        TerminationEvent::SigInt => RECORD_SIGINT,
        TerminationEvent::SigTerm => RECORD_SIGTERM,
    };
    let _ = OBSERVED_TERMINATION.compare_exchange(
        RECORD_NONE,
        record,
        Ordering::AcqRel,
        Ordering::Acquire,
    );
}

/// The exit cell for a cancelled run: the interruption code when an operator
/// signal was observed, otherwise the #509 success.
///
/// Read-once on purpose. A cancellation with no recorded event (MCP, a nested
/// engine token, any `token.cancel()`) is not an interruption and keeps exit 0,
/// and consuming the record guarantees that a later run in the same process
/// starts clean instead of replaying this one's code.
#[must_use]
pub(crate) fn take_interrupted_exit() -> CliExit {
    match OBSERVED_TERMINATION.swap(RECORD_NONE, Ordering::AcqRel) {
        RECORD_SIGINT => CliExit::Interrupted(TerminationEvent::SigInt),
        RECORD_SIGTERM => CliExit::Interrupted(TerminationEvent::SigTerm),
        _ => CliExit::Success,
    }
}

/// Stop the checkpoint flush watch and join it under a bounded budget.
///
/// #S13: timing out over a `JoinHandle` only DROPS it, which detaches the task
/// — the watch keeps running past the batch. The handle is aborted on timeout
/// and then joined, so nothing is left behind. Lives here, next to the run's
/// other shutdown coordination, because the batch flow that spawns the watch is
/// already at its file-size budget.
pub(crate) async fn stop_flush_watch(done: CancellationToken, task: Option<JoinHandle<()>>) {
    done.cancel();
    let Some(mut handle) = task else {
        return;
    };
    let grace = crate::cli::batch_flush::FLUSH_SHUTDOWN_TIMEOUT
        .saturating_add(std::time::Duration::from_secs(1));
    if tokio::time::timeout(grace, &mut handle).await.is_err() {
        warn!(
            timeout_secs = grace.as_secs(),
            "flush watch exceeded its shutdown budget — aborting it"
        );
        handle.abort();
        let _ = handle.await;
    }
}

#[cfg(test)]
mod tests {
    use super::forced_exit::armed_second_termination;
    use super::*;

    #[tokio::test]
    async fn a_fresh_guard_is_not_cancelled() {
        let guard = ShutdownGuard::install();
        assert!(!guard.is_cancelled());
    }

    #[tokio::test]
    async fn firing_the_token_marks_the_guard_cancelled() {
        let guard = ShutdownGuard::install();
        guard.token().cancel();
        assert!(guard.is_cancelled());
    }

    #[tokio::test]
    async fn the_listener_stops_when_the_token_is_fired_elsewhere() {
        let token = CancellationToken::new();
        // #2845: the real wait registers `sigaction`, which Miri cannot
        // execute. A never-resolving wait keeps the cancel-while-armed race
        // under test without touching the OS.
        let never_signals: TerminationWait = Box::pin(std::future::pending());
        let listener = tokio::spawn(wait_for_signal_from(token.clone(), never_signals));
        // Let the listener poll the termination wait before cancelling: without
        // this yield the task may never reach the wait, making the test vacuous.
        tokio::task::yield_now().await;
        token.cancel();
        listener.await.expect("listener must exit cleanly");
    }

    #[tokio::test]
    async fn dropping_the_guard_cancels_the_run_and_aborts_the_listener() {
        let token = {
            let guard = ShutdownGuard::install();
            guard.token()
        };
        // #S13: the guard's owner is gone, so nothing else can stop the run —
        // the drop itself must have fired the token.
        tokio::task::yield_now().await;
        assert!(
            token.is_cancelled(),
            "dropping the guard must cancel in-flight work"
        );
    }

    /// #1835: a REJECTED registration is not a termination event. The guard
    /// must NOT cancel the run — it waits for an explicit cancel, exactly
    /// like the crawl engine's handler, and says the same thing
    /// (`TERMINATION_REGISTRATION_REJECTED`).
    #[tokio::test]
    async fn a_rejected_registration_does_not_cancel_the_run() {
        let token = CancellationToken::new();
        let listener = tokio::spawn(wait_for_signal_from(
            token.clone(),
            Box::pin(async { None::<&'static str> }),
        ));

        tokio::time::timeout(std::time::Duration::from_secs(5), listener)
            .await
            .expect("the listener must return once the rejected registration reports itself")
            .expect("the listener task must not panic");

        assert!(
            !token.is_cancelled(),
            "a rejected registration must not cancel the run (#1835)"
        );
    }

    /// The other half of the same contract: a DELIVERED termination event
    /// still stops the run. The rejection path must not swallow real events.
    #[tokio::test]
    async fn a_delivered_termination_event_still_cancels_the_run() {
        let token = CancellationToken::new();
        let listener = tokio::spawn(wait_for_signal_from(
            token.clone(),
            Box::pin(async { Some("TEST_TERMINATION_EVENT") }),
        ));

        tokio::time::timeout(std::time::Duration::from_secs(5), listener)
            .await
            .expect("the listener must return once the event arrives")
            .expect("the listener task must not panic");

        assert!(
            token.is_cancelled(),
            "a delivered termination event must stop the run"
        );
    }

    /// T7A (#3140): the second listener is armed ONLY after the token fired.
    /// The injected wait must not be created (and thus not registered with
    /// the OS) while the run is alive; after the cancel it resolves and
    /// delivers the signal name for the caller to force the exit with.
    #[tokio::test]
    async fn second_listener_is_armed_only_after_the_token_fires() {
        use std::sync::atomic::Ordering;
        use std::sync::Arc;

        let token = CancellationToken::new();
        let armed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = Arc::clone(&armed);
        let second = move || {
            flag.store(true, Ordering::Relaxed);
            Box::pin(async { Some("TEST_SECOND_EVENT") }) as TerminationWait
        };
        let waiter = tokio::spawn(armed_second_termination(token.clone(), second));
        tokio::task::yield_now().await;
        assert!(
            !armed.load(Ordering::Relaxed),
            "the second listener must not be registered before the token fires \
             (a pre-armed stream would replay the FIRST signal)"
        );
        token.cancel();
        let name = tokio::time::timeout(std::time::Duration::from_secs(5), waiter)
            .await
            .expect("the armed wait must resolve once the token fired")
            .expect("the arming task must not panic");
        assert_eq!(name, Some("TEST_SECOND_EVENT"));
        assert!(
            armed.load(Ordering::Relaxed),
            "the second listener must be registered after the token fired"
        );
    }
}
