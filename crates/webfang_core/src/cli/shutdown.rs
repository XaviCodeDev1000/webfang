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
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tracing::Instrument;
use tracing::{info, warn};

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

/// Body of the forced-exit listener task (T7A, #3140): armed once the run's
/// cancellation fired, a SECOND termination signal — the operator's repeated
/// Ctrl+C — forces the exit. Today a second signal was observed by nobody: the
/// drain ran at its natural pace with no acknowledgement, and the only escape
/// was SIGKILL.
///
/// `second` creates the termination wait lazily: the stream must be
/// registered only AFTER the first signal was consumed, or the fresh instance
/// would receive a copy of that first signal and force an instant exit on the
/// first press (see `armed_second_termination`).
async fn wait_for_second_termination_then_force_exit(
    token: CancellationToken,
    second: impl FnOnce() -> TerminationWait,
) {
    if let Some(name) = armed_second_termination(token, second).await {
        warn!(
            signal = name,
            "second termination signal — forcing exit, in-flight drain abandoned"
        );
        force_exit(name);
    }
}

/// Wait for the run's cancellation, then for the next termination event.
///
/// Returns the delivered signal name for the caller to log and force with;
/// `None` (OS rejected the second registration) degrades to a plain drain —
/// the run keeps going, the same answer the other shutdown paths give
/// (#509, #1835). Split from [`wait_for_second_termination_then_force_exit`]
/// so tests can observe the arming order without killing the test process.
async fn armed_second_termination(
    token: CancellationToken,
    second: impl FnOnce() -> TerminationWait,
) -> Option<&'static str> {
    token.cancelled().await;
    second().await
}

/// Die by the signal the operator actually sent: restore its default
/// disposition and re-raise. That is the OS's own termination semantics, not a
/// webfang exit code — the interruption exit-code contract (130/143) belongs
/// to T7B (owner decision D3) and is deliberately untouched here.
#[allow(unsafe_code)] // SIG_DFL + raise: the process dies by the operator's own signal
fn force_exit(name: &str) -> ! {
    #[cfg(unix)]
    {
        let sig = match name {
            "SIGTERM" => libc::SIGTERM,
            "SIGHUP" => libc::SIGHUP,
            _ => libc::SIGINT,
        };
        // SAFETY: `signal` only swaps one signal's disposition inside this
        // process and `raise` delivers it to ourselves; neither takes or
        // retains pointers. With SIG_DFL restored, the kernel terminates the
        // process on delivery, so nothing runs past the raise.
        unsafe {
            libc::signal(sig, libc::SIG_DFL);
            libc::raise(sig);
        }
        // Unreachable in practice — the re-raised signal terminates the
        // process — but the function must stay total.
        std::process::exit(1);
    }
    #[cfg(not(unix))]
    {
        let _ = name;
        std::process::exit(1);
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
