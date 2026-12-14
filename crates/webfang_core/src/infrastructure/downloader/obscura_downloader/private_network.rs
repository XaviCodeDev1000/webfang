//! The browser backend's private-network relaxation is never silent (#3179).
//!
//! Obscura carries its own SSRF guard, so webfang delegates the range decision
//! to the pinned binary instead of restating the ranges (ADR-0016 decision D6).
//! An operator may relax that guard with `OBSCURA_ALLOW_PRIVATE_NETWORK`; the
//! variable *is* the declaration, so webfang must not refuse it — a deliberate
//! CI run and an accidental one are byte-identical in the child's environment.
//!
//! What D6 forbids is proceeding silently: a run that lets the browser backend
//! reach private addresses says so, every time, through the structured trace
//! and stderr alike. Both sinks are covered by one `warn!`, because the
//! subscriber writes to stderr (`infrastructure::observability::logging`) and
//! `FileTraceLayer` records the same event as JSONL.

use tracing::warn;

/// Operator switch that lets the obscura child reach private addresses.
///
/// Read and reported, never written and never stripped: the child inherits it,
/// which is exactly why the announcement is the only control webfang has.
pub const ALLOW_PRIVATE_NETWORK_VAR: &str = "OBSCURA_ALLOW_PRIVATE_NETWORK";

/// Whether `value` declares the relaxation.
///
/// Absent, empty, `0`, `false` and `no` — any case, surrounding whitespace
/// ignored — leave the guard on. Everything else counts as declared, including
/// obscura's own truthy spelling `1` and any value we do not recognize: an
/// unparseable declaration must never be reported as "guard on", because that
/// is the silent outcome this module exists to prevent.
pub fn is_relaxation_active(value: Option<&str>) -> bool {
    let Some(raw) = value else { return false };
    let normalized = raw.trim().to_ascii_lowercase();
    !matches!(normalized.as_str(), "" | "0" | "false" | "no")
}

/// Emit the announcement and report whether the relaxation is active.
///
/// `value` is injected rather than read here so a caller can decide without
/// touching process-global state; [`announce_relaxation_from_env`] is the
/// production wrapper. The event carries the layer it disables: layer 2 is the
/// obscura browser backend, which loses its private-network guard.
pub fn announce_relaxation(value: Option<&str>, layer: u8, task_id: &str) -> bool {
    if !is_relaxation_active(value) {
        return false;
    }
    warn!(
        event = "browser_private_network_relaxed",
        layer,
        component = "obscura",
        variable = ALLOW_PRIVATE_NETWORK_VAR,
        task_id,
        "browser backend private-network guard is relaxed by {ALLOW_PRIVATE_NETWORK_VAR}: \
         layer {layer} may reach private addresses"
    );
    true
}

/// [`announce_relaxation`] reading the inherited environment.
pub fn announce_relaxation_from_env(layer: u8, task_id: &str) -> bool {
    let value = std::env::var(ALLOW_PRIVATE_NETWORK_VAR).ok();
    announce_relaxation(value.as_deref(), layer, task_id)
}
