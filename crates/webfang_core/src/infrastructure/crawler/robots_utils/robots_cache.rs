//! The robots.txt cache — per-origin, single-flight, restartable failure
//! windows (D4, issue #3137).
//!
//! Extracted from `robots_utils.rs` to keep both under the file-size rule.
//!
//! Two invariants shape this module:
//!
//! 1. **Origin keying.** A robots.txt authority is the ORIGIN (scheme + host
//!    + port), not the bare host: `http://h` and `https://h` must not share a
//!    cell, or the first origin's failure poisons the second (D4 defect 5).
//! 2. **Restartable failure windows.** An `Unreachable` cell lives for
//!    [`ROBOTS_FAILURE_TTL`] and is then re-probed on the next check. The
//!    write-once shape #794 shipped would have turned a five-second 503 into
//!    a whole-session failure once the fail-open default flipped to
//!    fail-closed (D4 defect 3). Success states (`Rules`, `NoRobots`) keep
//!    the #794 session-lifetime contract — a session-bounded cache needs no
//!    success TTL, and the RFC's 24 h ceiling applies to persistent caches.

use std::sync::Arc;
use std::time::{Duration, Instant};

use dashmap::DashMap;
use tokio::sync::OnceCell;

use super::RobotsRules;

/// How long an `Unreachable` cell stays closed before the next check re-probes
/// robots.txt. D4 fixes the window at five minutes: long enough to ride out a
/// short outage without stampeding the origin, short enough that a crawl
/// recovers within one run.
pub(crate) const ROBOTS_FAILURE_TTL: Duration = Duration::from_secs(300);

/// Cached robots.txt outcome for ONE ORIGIN (D4 re-keying of #794).
///
/// Previously the cache stored only successes plus one conflated `AllowAll`
/// failure state — 404, 5xx, network and body-read errors all alike, keyed by
/// bare host, all fail-open. D4 splits the failure modes by RFC 9309:
///
/// - `Rules` — fetched and parsed; enforced for the session (no TTL).
/// - `NoRobots` — a definitive 4xx: "no robots.txt", the crawler MAY access
///   (§2.3.1.3). Session-lifetime, like `Rules`.
/// - `Unreachable` — 5xx / network / body-read transport failure
///   (§2.3.1.4): fail-CLOSED until the window elapses, then re-probed.
#[derive(Debug, Clone)]
pub(crate) enum RobotsCacheEntry {
    /// Successfully fetched and parsed robots.txt — real rules to match.
    Rules(Arc<RobotsRules>),
    /// A definitive 4xx (404 et al.): the origin has no reachable
    /// robots.txt. Fail-open is the RFC-mandated reading, kept and cached
    /// for the fetcher's lifetime (#794 behavior, now origin-keyed).
    NoRobots,
    /// The origin's robots.txt could not be obtained (5xx / network /
    /// body-read). Fail-CLOSED for [`ROBOTS_FAILURE_TTL`], then re-probed.
    /// The probe's cause is carried by the WARN event at failure time, not
    /// by the cell: the verdict only needs the remaining window.
    Unreachable {
        /// Monotonic instant (the fetcher's [`Clock`](crate::domain::clock::Clock))
        /// at which the last failed probe ended.
        fetched_at: Instant,
    },
}

/// Per-origin robots.txt cache (lock-free concurrent reads during crawl).
///
/// Each origin maps to a [`OnceCell`]-guarded decision: the first check
/// initializes it with exactly one probe, and concurrent first-checks share
/// that initialization instead of stampeding (#794). An expired `Unreachable`
/// cell is REMOVED and replaced by a fresh one, which restarts the
/// single-flight window per generation.
pub(crate) type RobotsCache = DashMap<String, Arc<OnceCell<Arc<RobotsCacheEntry>>>>;

/// Create a new empty robots.txt cache.
#[must_use]
pub(crate) fn new_robots_cache() -> RobotsCache {
    DashMap::new()
}

/// Create an initialized cache cell holding `entry` (test helper).
#[cfg(test)]
pub(crate) fn init_cache_cell(entry: RobotsCacheEntry) -> Arc<OnceCell<Arc<RobotsCacheEntry>>> {
    let cell = OnceCell::new();
    let _ = cell.set(Arc::new(entry));
    Arc::new(cell)
}

/// Whether an `Unreachable` cell may be re-probed at monotonic `now`.
pub(crate) fn unreachable_expired(entry: &RobotsCacheEntry, now: Instant) -> bool {
    match entry {
        RobotsCacheEntry::Unreachable { fetched_at, .. } => {
            now.duration_since(*fetched_at) >= ROBOTS_FAILURE_TTL
        },
        _ => false,
    }
}

/// Label for a cache entry in tracing fields.
pub(crate) fn entry_label(entry: &RobotsCacheEntry) -> &'static str {
    match entry {
        RobotsCacheEntry::Rules(_) => "rules",
        RobotsCacheEntry::NoRobots => "no_robots",
        RobotsCacheEntry::Unreachable { .. } => "unreachable",
    }
}
