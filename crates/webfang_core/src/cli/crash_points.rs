//! Crash-injection harness for the SIGKILL recovery matrix (design D6).
//!
//! Test-only by CONTRACT AND BY GATE (T1B, #3148): the mechanism compiles only
//! behind the `crash-injection` feature, which is OFF by default — a build
//! without it carries no self-kill path at all and never reads
//! `WEBFANG_CRASH_AT` (the runtime guard; a feature gate alone is not
//! sufficient). With the feature enabled the module stays inert unless the
//! `WEBFANG_CRASH_AT` environment variable is set, in which case pinned
//! [`hit`] sites across the pipeline terminate the process with `SIGKILL` at
//! deterministic positions so integration tests can prove crash-recovery
//! invariants end to end.
//!
//! # Environment
//!
//! - `WEBFANG_CRASH_AT=point_name` — die at the FIRST occurrence of `point_name`.
//! - `WEBFANG_CRASH_AT=point_name:n` — die at the Nth occurrence (1-based).
//! - An empty value deliberately arms nothing; a non-empty unparseable value
//!   emits one structured warning and arms nothing (it used to be discarded
//!   silently — the A0 execution finding behind this gate).
//!
//! # Cost when armed but unset
//!
//! One [`OnceLock`] read (an acquire load) per call site check; nothing else.
//! Without the feature: nothing — the call sites compile to no-ops.

/// Environment variable carrying the armed crash-point spec.
pub const ENV_VAR: &str = "WEBFANG_CRASH_AT";

/// Whether this build of the library carries the crash-injection mechanism
/// (the `crash-injection` feature). The binary-spawning test harness reads it
/// to build the child with the SAME feature state: the crash matrix gets a
/// mechanism-carrying child, the inertness contract an inert one (T1B, #3148).
pub const CRASH_INJECTION_ENABLED: bool = cfg!(feature = "crash-injection");

/// After discovery / resume filtering, before the first record save.
pub const PRE_FIRST_PERSIST: &str = "pre_first_persist";
/// Fetch flow returned (response complete) inside the scrape pipeline.
pub const MID_FETCH: &str = "mid_fetch";
/// After fetch + cleaning, before selector extraction.
pub const POST_FETCH_PRE_EXTRACT: &str = "post_fetch_pre_extract";
/// Inside selector/content extraction: HTML cleaned + selector applied,
/// Readability/content build not yet returned.
pub const MID_EXTRACTION: &str = "mid_extraction";
/// Extraction completed (ScrapedContent built), before the record/pipeline
/// stage persists anything.
pub const POST_EXTRACTION_PRE_PIPELINE: &str = "post_extraction_pre_pipeline";
/// Inside the JSONL writer loop: half of one append payload hits disk first.
pub const MID_JSONL_LINE: &str = "mid_jsonl_line";
/// The crawl loop just wrote a PERIODIC checkpoint and has not dispatched the
/// next URL yet: the periodic checkpoint is on disk, the frontier it carries is
/// the run's state, and nothing has been exported from memory. Kills the
/// dispatch-marked `visited` set against the export (#3079).
pub const AFTER_PERIODIC_CHECKPOINT: &str = "after_periodic_checkpoint";
/// In `CommitSession::commit_item`: flush ack received, EXPORTED not saved.
pub const POST_FLUSH_PRE_COMMIT: &str = "post_flush_pre_commit";
/// Inside a record-store save transaction while the store lock is held.
pub const WHILE_HOLDING_LOCK: &str = "while_holding_lock";
/// Record-store tmp fully written, before rename(2).
pub const TMP_WRITTEN_PRE_RENAME: &str = "tmp_written_pre_rename";
/// Record-store tmp PARTIALLY written (truncated artifact).
pub const MID_STATE_FILE_WRITE: &str = "mid_state_file_write";
/// During cancellation drain, before final persist (#2244 decision A): hit
/// once the export loop has observed the run's token, before `final_persist()`
/// writes the drained state. Reached by BOTH export paths (standard and
/// `--clean-ai`), and also when the drain had nothing left to drive — every
/// item already COMMITTED, or a cleaning phase that stopped before producing
/// a chunk (#2269, #2270).
pub const DURING_CANCEL_DRAIN: &str = "during_cancel_drain";

#[cfg(feature = "crash-injection")]
use std::env;
#[cfg(feature = "crash-injection")]
use std::sync::atomic::{AtomicU32, Ordering};
#[cfg(feature = "crash-injection")]
use std::sync::OnceLock;

#[cfg(feature = "crash-injection")]
static ARMED: OnceLock<Option<(String, u32)>> = OnceLock::new();

/// The unparseable spec `arm_from_env` found, if any (T1B, #3148). Recorded
/// here instead of warned about directly: `arm_from_env` runs at the CLI
/// entrypoint BEFORE the tracing subscriber is installed, so a `warn!` there
/// would be swallowed — the same trap T1A documented for the SSRF hatch
/// notice. [`emit_crash_spec_notice`] reads this after the subscriber is up.
#[cfg(feature = "crash-injection")]
static INVALID_SPEC: OnceLock<String> = OnceLock::new();

/// Occurrences of the armed point already observed. Only one point can be
/// armed per process, so a single counter is sufficient.
#[cfg(feature = "crash-injection")]
static SEEN: AtomicU32 = AtomicU32::new(0);

/// Feature-off stub: the env var is never read, so nothing is armed, nothing
/// is rejected, and there is nothing to record. `main.rs` calls this at the
/// entrypoint in every build, so the stub must exist in feature-off
/// compilations (E0425 without it — the default binary build has no feature).
#[cfg(not(feature = "crash-injection"))]
pub fn arm_from_env() {}

/// Parse `WEBFANG_CRASH_AT` once, arming (or deliberately not arming) every
/// [`hit`] site for this process. Called once, early in the CLI entrypoint.
///
/// An empty value deliberately arms nothing. A non-empty value that fails to
/// parse arms nothing and is RECORDED for
/// [`emit_crash_spec_notice`] to announce once the subscriber is up (T1B,
/// #3148): discarding it silently is how the discard stayed invisible until
/// the A0 execution finding.
#[cfg(feature = "crash-injection")]
pub fn arm_from_env() {
    let Ok(raw) = env::var(ENV_VAR) else {
        return;
    };
    match parse_spec(&raw) {
        Some(spec) => {
            let _ = ARMED.set(Some(spec));
        },
        None => {
            if !raw.trim().is_empty() {
                let _ = INVALID_SPEC.set(raw);
            }
        },
    }
}

/// Announce a rejected `WEBFANG_CRASH_AT` spec, once, AFTER the tracing
/// subscriber is installed (T1B, #3148). Wired next to the SSRF hatch notice
/// in the orchestrator, which runs the same post-subscriber path. A no-op
/// when nothing was rejected.
///
/// Without the feature this is a no-op stub: the env var is never read, so
/// there is nothing to announce.
#[cfg(feature = "crash-injection")]
pub fn emit_crash_spec_notice() {
    let Some(spec) = INVALID_SPEC.get() else {
        return;
    };
    tracing::warn!(
        target: "webfang",
        notice = "crash_spec_rejected",
        var = ENV_VAR,
        spec = %spec,
        "{ENV_VAR} = {spec:?} is not a parseable crash-point spec — no crash \
         point was armed. Expected `point_name` or `point_name:n`."
    );
}

/// Feature-off stub: the env var is never read, so nothing was ever rejected
/// and there is nothing to announce.
#[cfg(not(feature = "crash-injection"))]
pub fn emit_crash_spec_notice() {}

/// Parse `"point_name"` or `"point_name:n"` into `(name, occurrence)` with a
/// 1-based occurrence defaulting to 1.
#[cfg(feature = "crash-injection")]
fn parse_spec(raw: &str) -> Option<(String, u32)> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    match raw.rsplit_once(':') {
        Some((name, n)) => match n.trim().parse::<u32>() {
            Ok(n) if n >= 1 => Some((name.trim().to_owned(), n)),
            _ => None,
        },
        None => Some((raw.to_owned(), 1)),
    }
}

/// True only when THIS call is the armed occurrence for `name`.
#[cfg(feature = "crash-injection")]
fn is_my_turn(name: &str) -> bool {
    match ARMED.get() {
        Some(Some((target, occurrence))) if target == name => {
            let seen = SEEN.fetch_add(1, Ordering::Relaxed);
            seen + 1 == *occurrence
        },
        _ => false,
    }
}

/// True when `name` is the armed target at all (any occurrence). Used by call
/// sites that must do partial work BEFORE dying (torn-artifact injection).
///
/// Without the feature this is `false` unconditionally: the runtime guard —
/// nothing can be armed because the env var is never read.
#[cfg(feature = "crash-injection")]
#[must_use]
pub fn is_armed_for(name: &str) -> bool {
    ARMED
        .get()
        .is_some_and(|armed| armed.as_ref().is_some_and(|(target, _)| target == name))
}

/// Feature-off stub: nothing can be armed because the env var is never read.
#[cfg(not(feature = "crash-injection"))]
#[must_use]
pub fn is_armed_for(_name: &str) -> bool {
    false
}

/// Die by `SIGKILL` when `name` is the armed crash point at its armed
/// occurrence. Returns immediately when unarmed or not the targeted site.
#[cfg(feature = "crash-injection")]
pub fn hit(name: &str) {
    if !is_my_turn(name) {
        return;
    }
    tracing::warn!(point = name, "crash-injection harness: killing self");
    kill_self();
}

/// Feature-off no-op: the runtime guard of the gate (T1B, #3148). The call
/// sites compile unchanged, the env var is never read, and nothing can kill
/// the process.
#[cfg(not(feature = "crash-injection"))]
pub fn hit(_name: &str) {}

#[cfg(all(unix, feature = "crash-injection"))]
// Test-only crash injection by contract: SIGKILL to our own pid is the
// one legitimate use of unsafe here; the workspace forbids unsafe elsewhere.
#[allow(unsafe_code)]
fn kill_self() -> ! {
    // The kernel DISCARDS a `SIGKILL` sent from INSIDE its own PID namespace
    // to that namespace's init (the PID-1 special case): `kill()` returns 0
    // and the signal NEVER arrives. Sending it and waiting for it IS the
    // hang, so the detection comes BEFORE the signal: the only observable
    // sign is the pid, and in that environment `getpid() == 1` (#2066).
    // SAFETY: `getpid()` takes no arguments and touches no memory: it
    // returns the calling process's own pid, which is always a valid pid.
    if unsafe { libc::getpid() } == 1 {
        die_diagnostically(
            "SIGKILL was discarded: this process is the init of its PID namespace, \
             and the kernel drops a signal sent to it",
        );
    }
    // SAFETY: `getpid()` always returns the calling process's own valid pid;
    // `SIGKILL` cannot be caught, blocked, or ignored, so `kill` never
    // returns on success. Using `getpid()` instead of converting
    // `std::process::id()` removes the `i32` conversion fallback entirely:
    // there is no value (in particular never `-1`, which would broadcast to
    // every signalable process) that can miss the current process (#1124).
    let refused = unsafe { libc::kill(libc::getpid(), libc::SIGKILL) } != 0;
    if refused {
        // `kill` DID return, so no signal is pending: falling through would
        // let the pipeline continue as if the crash point had never fired.
        // This branch — a seccomp filter or a PID-namespace block — is the
        // only legitimate reason to abort, and it names its errno so a death
        // by `SIGABRT` is diagnosable from `child_stderr` alone.
        die_diagnostically(&format!(
            "SIGKILL was refused: {}",
            std::io::Error::last_os_error()
        ));
    }
    // `kill` returned 0: the signal is PENDING, not yet delivered — it is taken
    // when this thread next returns to a point where signals can be handled.
    // Falling through to `abort()` would race that delivery with a synchronous
    // `SIGABRT`, and on `macos-latest` the abort won: the crash matrix asserted
    // `SIGKILL(9)` and observed `unix_wait_status(6)` (#2063). Wait for the
    // signal instead. `SIGKILL` cannot be caught, blocked or ignored, so this
    // wait always ends in the process dying by the very signal the matrix
    // asserts on — never in a hang.
    loop {
        // SAFETY: `pause(2)` takes no arguments and touches no memory. It
        // returns only after a signal HANDLER has run, and `SIGKILL` has none,
        // so this never returns; a caught signal would return `EINTR` and
        // simply re-enter the wait.
        unsafe { libc::pause() };
    }
}

/// The ONE diagnostic death path of the crash-injection harness: a structured
/// error that NAMES what happened, and then abort.
///
/// Both branches — the refused `kill` and the discarded one — go through it,
/// so a single test covers both. A path that only one branch used would
/// leave the other one uncovered, which is how the discarded case stayed
/// invisible until #2066.
///
/// `#[cfg(unix)]` because its only callers are the two branches of the
/// `#[cfg(unix)]` `kill_self` below: the `#[cfg(not(unix))]` replacement that
/// Windows and macOS compile does not use it, so without the gate the helper
/// is dead code there — invisible to every Linux gate, and exactly what the
/// cfg(windows) cross-lint caught in this file.
#[cfg(all(unix, feature = "crash-injection"))]
fn die_diagnostically(reason: &str) -> ! {
    tracing::error!(
        error = reason,
        "crash-injection harness: terminating with abort"
    );
    std::process::abort();
}

#[cfg(all(not(unix), feature = "crash-injection"))]
fn kill_self() -> ! {
    tracing::error!("crash-injection harness requires unix; continuing without crash");
    std::process::abort()
}

// The harness internals these tests exercise compile only with the feature;
// the feature-off contract is pinned by `crash_injection_inertness_test.rs`
// (integration) instead.
#[cfg(all(test, feature = "crash-injection"))]
mod tests {
    use super::*;

    #[test]
    fn bare_point_defaults_to_first_occurrence() {
        assert_eq!(parse_spec("mid_fetch"), Some(("mid_fetch".to_owned(), 1)));
    }

    #[test]
    fn numbered_point_parses_occurrence() {
        assert_eq!(
            parse_spec("mid_jsonl_line:3"),
            Some(("mid_jsonl_line".to_owned(), 3))
        );
    }

    #[test]
    fn empty_and_invalid_specs_arm_nothing() {
        assert_eq!(parse_spec(""), None);
        assert_eq!(parse_spec("   "), None);
        assert_eq!(parse_spec("point:0"), None);
        assert_eq!(parse_spec("point:abc"), None);
        assert_eq!(parse_spec("point:-2"), None);
    }

    #[test]
    fn unarmed_process_never_matches() {
        // ARMED was never initialized in this test process.
        assert!(!is_armed_for(PRE_FIRST_PERSIST));
        assert!(!is_my_turn(PRE_FIRST_PERSIST));
    }

    #[cfg(unix)]
    #[allow(unsafe_code)]
    #[test]
    fn current_pid_is_signalable_without_conversion_fallback() {
        // Regression proof for #1124: `kill_self` targets the process via
        // `libc::getpid()`, so no `u32 -> i32` conversion (and its `-1`
        // broadcast fallback) exists on the crash path. This pins the
        // underlying platform assumption that the pid fits the `kill(2)`
        // argument without loss.
        // SAFETY: `getpid()` is always safe to call; it takes no arguments
        // and only returns the calling process's pid.
        let pid = unsafe { libc::getpid() };
        assert!(pid > 0, "getpid must return a positive pid");
    }
}
