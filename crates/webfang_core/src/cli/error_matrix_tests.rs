use super::*;
use crate::cli::shutdown::{
    record_termination_event, TerminationEvent, EXIT_INTERRUPTED_SIGINT, EXIT_INTERRUPTED_SIGTERM,
};
use crate::error::ErrorClass;
use std::process::Termination;

// ====================================================================
// Error Classification Matrix — Sprint 1-2 P0-err final DoD item.
// Contract: docs/error-classification-matrix.md (ID 261bdb66).
// ====================================================================

/// The matrix document and these helpers are one contract written twice, and
/// nothing used to check they still agreed — which is exactly how F-10 could be
/// reported as "taxonomy still partial" with no way to say what was missing
/// (#1294). This test reads the document: every class must have a row, a row
/// naming a number must match the helper's number, and a class the helper
/// refuses to pin must be documented as variant- or outcome-dependent.
#[test]
fn matrix_doc_agrees_with_the_class_exit_helpers() {
    const DOC: &str = include_str!("../../../../docs/error-classification-matrix.md");

    /// Two-column rows under the "Default exit codes by class" heading.
    fn default_exit_rows() -> Vec<(String, String)> {
        let mut rows = Vec::new();
        let mut inside = false;
        for line in DOC.lines() {
            if let Some(rest) = line.strip_prefix("## ") {
                inside = rest.starts_with("Default exit codes by class");
                continue;
            }
            if !inside || !line.starts_with('|') {
                continue;
            }
            let cells: Vec<String> = line
                .trim_matches('|')
                .split('|')
                .map(str::trim)
                .map(str::to_owned)
                .collect();
            if cells.len() < 2 || cells[0].starts_with("---") || cells[0].contains("Class") {
                continue;
            }
            rows.push((cells[0].clone(), cells[1].clone()));
        }
        assert!(!rows.is_empty(), "the document exposes no exit-code rows");
        rows
    }

    let rows = default_exit_rows();
    for class in [
        ErrorClass::TransientRetriable,
        ErrorClass::TransientBackoff,
        ErrorClass::PermanentFatal,
        ErrorClass::InternalFatal,
        ErrorClass::DomainRecoverable,
    ] {
        let needle = format!("`{class:?}`");
        let right = rows
            .iter()
            .find(|(left, _)| left.contains(&needle))
            .map(|(_, right)| right.clone())
            .unwrap_or_else(|| {
                panic!("the matrix has no row naming {needle}; the helper is undocumented")
            });
        match default_exit_code_for_class(class) {
            Some(code) => {
                let documented: Vec<&str> = right
                    .split(|c: char| !c.is_ascii_digit())
                    .filter(|part| !part.is_empty())
                    .collect();
                assert!(
                    documented.contains(&code.to_string().as_str()),
                    "{class:?}: the document says {right:?} but the helper returns {code}"
                );
            },
            None => assert!(
                right.contains("varies") || right.contains(';'),
                "{class:?}: the helper returns None on purpose, so the row must say \
                     the exit depends on the variant or the outcome, got {right:?}"
            ),
        }
    }
}

/// #3436: the numeric exit codes are defined ONCE, as the `EXIT_*` constants
/// in `cli/error.rs`; the matrix document is the contract pinned against
/// them. The class-defaults test above covers only the default table, so
/// this test parses every exit number in the Family tables and the
/// Typed-overrides table: each documented code must be carried by a
/// constant, and each constant must be named by the document at least once.
/// A code invented in prose, or a constant dropped from the prose, fails.
#[test]
fn matrix_doc_exit_codes_are_exit_constants() {
    const DOC: &str = include_str!("../../../../docs/error-classification-matrix.md");
    const KNOWN: [u8; 12] = [
        EXIT_SUCCESS,
        EXIT_EMPTY_DISCOVERY,
        EXIT_SCRAPER_FAILURE,
        EXIT_USAGE_ERROR,
        EXIT_DATA_ERROR,
        EXIT_UNAVAILABLE,
        EXIT_SSRF_BLOCKED,
        EXIT_WAF_BLOCKED,
        EXIT_IO_ERROR,
        EXIT_PROTOCOL,
        EXIT_FORBIDDEN,
        EXIT_CONFIG,
    ];

    #[derive(PartialEq)]
    enum Mode {
        Family,
        Overrides,
    }

    let mut documented: Vec<u8> = Vec::new();
    let mut mode: Option<Mode> = None;
    for line in DOC.lines() {
        if let Some(rest) = line.strip_prefix("## ") {
            mode = rest
                .starts_with("Typed overrides over class defaults")
                .then_some(Mode::Overrides);
            continue;
        }
        if let Some(rest) = line.strip_prefix("### ") {
            mode = rest.starts_with("Family").then_some(Mode::Family);
            continue;
        }
        let Some(current) = &mode else { continue };
        if !line.starts_with('|') {
            continue;
        }
        let cells: Vec<String> = line
            .trim_matches('|')
            .split('|')
            .map(str::trim)
            .map(str::to_owned)
            .collect();
        let exit_cell = match current {
            Mode::Family if cells.len() >= 5 => &cells[3],
            Mode::Overrides if cells.len() >= 3 => &cells[1],
            _ => continue,
        };
        if exit_cell.starts_with("---") || exit_cell == "Exit" {
            continue;
        }
        for part in exit_cell.split(|c: char| !c.is_ascii_digit()) {
            if part.is_empty() {
                continue;
            }
            let code: u8 = part
                .parse()
                .unwrap_or_else(|_| panic!("matrix exit code {part:?} does not fit u8: {line}"));
            assert!(
                KNOWN.contains(&code),
                "the matrix names exit code {code} but no EXIT_* constant carries it: {line}"
            );
            documented.push(code);
        }
    }
    assert!(
        !documented.is_empty(),
        "the matrix families/overrides tables expose no exit codes"
    );
    for constant in KNOWN {
        assert!(
            documented.contains(&constant),
            "EXIT_* constant {constant} is never named in the matrix family/override tables"
        );
    }
}

// DoD: each ErrorClass maps to its documented default exit code.
#[test]
fn default_exit_code_transient_retriable_is_69() {
    assert_eq!(
        default_exit_code_for_class(ErrorClass::TransientRetriable),
        Some(EXIT_UNAVAILABLE)
    );
}

#[test]
fn default_exit_code_transient_backoff_is_69() {
    assert_eq!(
        default_exit_code_for_class(ErrorClass::TransientBackoff),
        Some(EXIT_UNAVAILABLE)
    );
}

#[test]
fn default_exit_code_internal_fatal_is_scraper_failure_never_usage() {
    // InternalFatal must map to ScraperFailure (3), NEVER UsageError 64:
    // an internal bug is not user error.
    assert_eq!(
        default_exit_code_for_class(ErrorClass::InternalFatal),
        Some(EXIT_SCRAPER_FAILURE)
    );
}

#[test]
fn permanent_fatal_has_no_single_default_exit() {
    // Variant-dependent per contract rows (64/65/69/76/77/78): forcing a
    // single code here would be wrong, so the mapping honestly returns None.
    assert_eq!(
        default_exit_code_for_class(ErrorClass::PermanentFatal),
        None
    );
}

#[test]
fn domain_recoverable_has_no_single_default_exit() {
    // Contract: 0 if any item succeeded; 65 if ALL items failed — decided
    // by run outcome, not by the class alone.
    assert_eq!(
        default_exit_code_for_class(ErrorClass::DomainRecoverable),
        None
    );
}

#[test]
fn cli_exit_for_class_transient_maps_to_network_error_variant() {
    let exit = cli_exit_for_class(ErrorClass::TransientRetriable, "boom");
    assert!(matches!(exit, Some(CliExit::NetworkError(_))));
    assert_eq!(exit.unwrap().report(), ExitCode::from(EXIT_UNAVAILABLE));
}

#[test]
fn cli_exit_for_class_internal_fatal_maps_to_scraper_failure_variant() {
    let exit = cli_exit_for_class(ErrorClass::InternalFatal, "bug");
    assert!(matches!(exit, Some(CliExit::ScraperFailure(_))));
    assert_eq!(exit.unwrap().report(), ExitCode::from(EXIT_SCRAPER_FAILURE));
}

#[test]
fn cli_exit_for_class_variant_dependent_classes_return_none() {
    assert_eq!(cli_exit_for_class(ErrorClass::PermanentFatal, "x"), None);
    assert_eq!(cli_exit_for_class(ErrorClass::DomainRecoverable, "x"), None);
}

// ---- Special cell — Cancelled / Interrupted (#840, #3162) ----
//
// The recorder these tests drive is process-wide, because the signal it records
// is process-wide. nextest gives every test its own process; `cargo test` shares
// one, so every test that records or reads the recorder holds `recorder_guard()`
// and every test that records CONSUMES what it wrote (`cancelled_exit` is
// read-once). No test can hand a stale signal code to another one.

/// Serializes the tests that touch the process-wide termination recorder.
static RECORDER: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Hold the recorder for the duration of one test; a panicking test poisons it,
/// and the poison is recovered into exclusive access (a test bug, not state).
fn recorder_guard() -> std::sync::MutexGuard<'static, ()> {
    RECORDER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// #840, restated for #3162 (S4): the interruption cell is still intercepted
/// BEFORE classification-based routing, but it is no longer a success. A SIGINT
/// that stopped the run exits 130 — POSIX 128+2 — and still wins over every
/// classification arm below it.
#[test]
fn cancelled_maps_to_interrupted_exit_before_classification() {
    let _guard = recorder_guard();
    record_termination_event("SIGINT");
    let exit = cancelled_exit(true).expect("an operator interruption must yield an exit");
    assert_eq!(exit, CliExit::Interrupted(TerminationEvent::SigInt));
    assert_eq!(exit.report(), ExitCode::from(EXIT_INTERRUPTED_SIGINT));
}

/// The other half of D3: SIGTERM exits 143 (POSIX 128+15). A service manager
/// stopping the run must not look like the operator pressing Ctrl+C.
#[test]
fn sigterm_maps_to_exit_143_after_the_drain() {
    let _guard = recorder_guard();
    record_termination_event("SIGTERM");
    let exit = cancelled_exit(true).expect("an operator interruption must yield an exit");
    assert_eq!(exit, CliExit::Interrupted(TerminationEvent::SigTerm));
    assert_eq!(exit.report(), ExitCode::from(EXIT_INTERRUPTED_SIGTERM));
}

/// S5: SIGHUP drains like SIGINT/SIGTERM but carries NO distinct code. D3 named
/// only 130 and 143, so no 129 is invented and the run keeps exit 0.
#[test]
fn sighup_records_no_distinct_code_and_keeps_exit_0() {
    let _guard = recorder_guard();
    record_termination_event("SIGHUP");
    assert_eq!(TerminationEvent::from_event_name("SIGHUP"), None);
    let exit = cancelled_exit(true).expect("cancellation must yield an exit");
    assert_eq!(exit, CliExit::Success);
    assert_eq!(exit.report(), ExitCode::from(EXIT_SUCCESS));
}

/// L3 constraint: the mapping fires ONLY for a real observed termination
/// signal. A programmatic cancel (MCP, a nested engine token, any
/// `token.cancel()`) records no event, so it keeps #509's exit 0 — the
/// behaviour every non-operator caller already depends on.
#[test]
fn a_programmatic_cancellation_without_a_signal_still_exits_0() {
    let _guard = recorder_guard();
    // Nothing is recorded here: every recording test above consumed its own
    // event, so an empty recorder is the deterministic precondition.
    let exit = cancelled_exit(true).expect("cancellation must yield an exit");
    assert_eq!(exit, CliExit::Success);
    assert_eq!(exit.report(), ExitCode::from(EXIT_SUCCESS));
}

/// The record must not leak between runs inside one process: `cancelled_exit`
/// is READ-ONCE, so a second cancelled run reports the programmatic exit 0
/// instead of replaying the first run's signal code.
#[test]
fn the_recorded_signal_is_read_once_so_runs_do_not_leak_into_each_other() {
    let _guard = recorder_guard();
    record_termination_event("SIGINT");
    let first = cancelled_exit(true).expect("an operator interruption must yield an exit");
    assert_eq!(first.report(), ExitCode::from(EXIT_INTERRUPTED_SIGINT));
    let second = cancelled_exit(true).expect("cancellation must yield an exit");
    assert_eq!(second, CliExit::Success);
    assert_eq!(second.report(), ExitCode::from(EXIT_SUCCESS));
}

/// PRESERVE: a run that was never cancelled keeps no interception at all, and
/// reading nothing leaves the recorder untouched for the next run.
#[test]
fn non_cancelled_run_yields_no_cancelled_interception() {
    assert_eq!(cancelled_exit(false), None);
}
