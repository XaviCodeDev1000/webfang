//! The second-signal listener (T7A, #3140) — split from [`super`] so that
//! `shutdown` stays under the 500-line hard limit once T7A's forced exit and
//! T7B's interruption exit codes (D3/#3162) meet in the same module.
//!
//! This module owns exactly one concern: once the run's cancellation fired, a
//! SECOND termination signal forces the exit instead of waiting for the drain
//! to reach its natural end. It takes the termination wait as a closure, so it
//! never reaches into `super`'s signal plumbing.

use crate::application::crawler::ports::TerminationWait;
use tokio_util::sync::CancellationToken;
use tracing::warn;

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
pub(super) async fn wait_for_second_termination_then_force_exit(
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
pub(super) async fn armed_second_termination(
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
