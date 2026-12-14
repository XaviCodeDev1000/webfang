//! Termination decisions and drain-bound constants for the crawl engine.
//!
//! Extracted from `engine.rs` (#3320) as a pure move: the shutdown-signal
//! type, the ONE termination outcome both shutdown authorities share, the
//! single warning every authority emits for a rejected registration, and
//! the two timing margins the no-progress bound and the failed-run drain
//! keep. `engine.rs` re-exports every item at its previous path, so no
//! caller sees a difference.

use std::sync::{atomic::AtomicBool, Arc};
use std::time::Duration;

/// Shared shutdown signal — set to `true` when SIGINT/SIGTERM received.
pub(crate) type ShutdownSignal = Arc<AtomicBool>;

/// What a termination-source wait means for the run's shutdown (#1835).
///
/// ONE decision, TWO authorities: the crawl engine ([`Engine`](super::Engine)) and the CLI
/// shutdown guard ([`crate::cli::shutdown`]) both map the wait's outcome
/// through this type, so a REJECTED registration cannot mean "stop the run"
/// in one site and "keep going" in the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TerminationOutcome {
    /// A termination event arrived — the run drains.
    Event(&'static str),
    /// The OS rejected the registration — the process has NO termination
    /// source at all. The run keeps going and waits for an explicit cancel
    /// (#509).
    RegistrationRejected,
}

impl TerminationOutcome {
    /// Classify the result of a termination-source wait.
    ///
    /// `None` means the OS refused the handler — never "nothing happened"
    /// (the same meaning the termination port gives it, #509).
    #[must_use]
    pub(crate) fn from_wait(result: Option<&'static str>) -> Self {
        match result {
            Some(name) => Self::Event(name),
            None => Self::RegistrationRejected,
        }
    }

    /// Whether this outcome must stop the run.
    ///
    /// A REJECTED registration does NOT: the process has NO termination
    /// source, and stopping on a transient registration failure would
    /// silently end an unattended run (#1835). An explicit cancel still
    /// stops it.
    #[must_use]
    pub(crate) fn stops_run(self) -> bool {
        matches!(self, Self::Event(_))
    }
}

/// The single warning EVERY shutdown authority emits when the OS rejects the
/// termination-source registration (#1835, #2193).
///
/// One definition, THREE call sites: the crawl engine ([`Engine`](super::Engine)), the CLI
/// shutdown guard ([`crate::cli::shutdown`]) and the MCP server answer a
/// rejected registration the SAME way (the shared `TerminationOutcome`
/// decision), so they must also SAY the same thing — a shared string has to
/// describe shared behaviour.
///
/// `pub` because the third site lives in ANOTHER crate: `webfang_mcp` cannot
/// reach a `pub(crate)` item of `webfang_core`, so while this constant was
/// crate-private the MCP server kept a wording of its own for the same fact —
/// three texts for one event, and no way for a reader to tell that the other
/// two were saying the same thing (#2193).
pub const TERMINATION_REGISTRATION_REJECTED: &str =
    "interrupt handler registration failed — graceful shutdown will only respond to an explicit cancel";

/// Strict margin the no-progress bound keeps over a page's retry ladder (#3266).
///
/// The bound must be STRICTLY greater than the ladder it tolerates, never equal
/// to it: a page answered on its FINAL attempt lands exactly on the ladder's own
/// ceiling, so a bound of the same length turns the stall verdict into a race
/// between that attempt and the detector (`crawl_loop::wait_for_task`), and the
/// same page is collected or failed depending on scheduling noise. One second of
/// headroom costs a genuinely wedged run nothing and makes the classification
/// deterministic.
///
/// This term replaces the flat `SHUTDOWN_GRACE_SECS` the bound used to add;
/// [`Engine::worker_wait_bound`](super::Engine::worker_wait_bound) records what that
/// grace covered and where each part of that coverage lives now.
pub(crate) const LADDER_BOUNDARY_MARGIN: Duration = Duration::from_secs(1);

/// Drain grace after a FAILED loop (#2338).
///
/// A failed loop already ran `cancel_run()` (#2313) and carries its reason:
/// responsive workers are unwinding and finish within this grace, and the
/// wedged one was already declared hung — draining it again at the full
/// [`worker_wait_bound`](super::Engine::worker_wait_bound) doubles the failure latency for zero information.
/// The failure is reported at detection + this grace, not detection + bound.
pub(crate) const FAILED_RUN_DRAIN_GRACE: Duration = Duration::from_secs(1);
