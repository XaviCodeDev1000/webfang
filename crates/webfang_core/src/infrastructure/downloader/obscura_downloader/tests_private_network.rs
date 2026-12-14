//! Pins the "the relaxation is never silent" contract of #3179.
//!
//! The assertions read the emitted tracing event, which is the same payload
//! that reaches `--trace-file` and stderr: the subscriber installed by
//! [`LogBuffer`] is the crate's shared capture harness, so a passing assertion
//! here describes what an operator actually sees.

use super::private_network::{
    announce_relaxation, is_relaxation_active, ALLOW_PRIVATE_NETWORK_VAR,
};
use crate::infrastructure::observability::test_log_capture::LogBuffer;

const LAYER: u8 = 2;
const TASK_ID: &str = "issue-3179-task";

/// The announcement names the layer it disables and the variable that
/// declared it — the two facts an operator needs to understand the run.
#[test]
fn issue_3179_relaxation_is_announced_with_layer_and_variable() {
    let captured = LogBuffer::run(|| {
        let announced = announce_relaxation(Some("1"), LAYER, TASK_ID);
        assert!(announced, "an active declaration must be announced");
    });

    let text = captured.text();
    assert!(
        text.contains("browser_private_network_relaxed"),
        "the announcement event must be emitted, captured: {text}"
    );
    assert!(
        text.contains("layer=2"),
        "the announcement must name the layer it disables, captured: {text}"
    );
    assert!(
        text.contains(ALLOW_PRIVATE_NETWORK_VAR),
        "the announcement must name the declaring variable, captured: {text}"
    );
    assert!(
        text.contains(TASK_ID),
        "the announcement must stay attributable to the run, captured: {text}"
    );
}

/// Silence is the forbidden outcome, so every spelling of "not declared"
/// must leave the guard on and emit nothing.
#[test]
fn issue_3179_absent_or_falsy_variable_stays_silent() {
    for value in [
        None,
        Some(""),
        Some("0"),
        Some("false"),
        Some("NO"),
        Some("  0  "),
    ] {
        let captured = LogBuffer::run(|| {
            assert!(
                !announce_relaxation(value, LAYER, TASK_ID),
                "{value:?} must not count as a declaration"
            );
        });
        assert!(
            !captured.text().contains("browser_private_network_relaxed"),
            "{value:?} must emit no announcement, captured: {}",
            captured.text()
        );
        assert!(!is_relaxation_active(value), "{value:?} is not active");
    }
}

/// An unrecognized value is still a declaration: reporting it as "guard on"
/// would be exactly the silent relaxation this contract forbids.
#[test]
fn issue_3179_unrecognized_value_counts_as_declared() {
    for value in [Some("1"), Some("true"), Some("yes"), Some("anything-else")] {
        let captured = LogBuffer::run(|| {
            assert!(
                announce_relaxation(value, LAYER, TASK_ID),
                "{value:?} must be announced"
            );
        });
        assert!(
            captured.text().contains("browser_private_network_relaxed"),
            "{value:?} must emit the announcement, captured: {}",
            captured.text()
        );
    }
}
