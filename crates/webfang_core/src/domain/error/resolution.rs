//! The resolver's resolution marker (#2784).
//!
//! A name that never comes back and a SYN that never gets through look the
//! same from the outside: both end in a timeout while the connection is being
//! established. The marker tells them apart: the resolver marks the host while
//! a resolution is in flight, and a failure that arrives while the mark is
//! still set is a **resolution** failure, not a connect one.
//!
//! Each attempt has its own token. A resolution that belongs to another attempt
//! leaves the cause undecided, and `unknown` is the honest answer.

use crate::domain::error::cause::NetworkCause;

pub(crate) mod attempt_token;

use attempt_token::{current_attempt_token, AttemptToken};

/// The state of the name resolutions in flight for a host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolutionState {
    /// No resolution is in flight for that host: the name resolved (or was
    /// never needed), so the failure is NOT a resolution failure.
    None,
    /// This attempt's resolution has NOT finished: the name never came back,
    /// so the failure IS a resolution failure.
    ThisRequest,
    /// A resolution for that host belongs to another attempt, so this failure
    /// cannot be attributed — the honest answer is `unknown`.
    OtherRequest,
}

/// How long a mark stays EVIDENCE.
///
/// A mark older than this says nothing about the request that is failing now:
/// it belongs to a resolution abandoned long before this request began. The
/// expired marks are dropped, so the tracker cannot grow with the history of a
/// long run (#2784).
const MARK_TTL: std::time::Duration = std::time::Duration::from_secs(300);

/// How many hosts the tracker holds at most.
///
/// A batch against thousands of different hosts must not turn the tracker into
/// a memory leak. Dropping a host can only COST an attribution (the cause
/// falls back to `unknown` or to the classifier's own), never invent one
/// (#2784).
const MAX_TRACKED_HOSTS: usize = 256;

/// How many unfinished resolutions are kept per host.
const MAX_MARKS_PER_HOST: usize = 16;

/// How many successful resolutions are kept per host.
///
/// Sixteen recent successes cover the same bounded concurrency window as the
/// unfinished marks. Older successes cannot veto another attempt's evidence.
const MAX_RESOLVED_PER_HOST: usize = 16;

/// Tracks the name resolutions in flight, per host.
///
/// The resolver marks a host as "resolving" when it starts and clears the mark
/// when it finishes. A failure that arrives while this attempt's mark is still
/// set is a resolution that never came back (#2784).
///
/// The tracker is BOUNDED on four axes: at most [`MAX_MARKS_PER_HOST`]
/// unfinished marks and [`MAX_RESOLVED_PER_HOST`] successes per host, at most
/// [`MAX_TRACKED_HOSTS`] hosts, and evidence older than [`MARK_TTL`] expires.
#[derive(Debug)]
pub struct ResolutionTracker {
    marks: std::sync::Mutex<std::collections::HashMap<String, HostResolutions>>,
    /// How long a mark stays evidence.
    ttl: std::time::Duration,
}

impl Default for ResolutionTracker {
    fn default() -> Self {
        Self::with_ttl(MARK_TTL)
    }
}

/// What the tracker knows about one host.
#[derive(Debug, Default)]
struct HostResolutions {
    /// Resolutions that started and NEVER COMPLETED, keyed by attempt.
    ///
    /// A resolution that was CANCELLED — the client gave up waiting for it —
    /// stays here: that abandonment IS the evidence that the name never came
    /// back. A resolution that completed (answer or error) is removed.
    unfinished: Vec<(AttemptToken, std::time::Instant)>,
    /// Successful resolutions, keyed by the attempt they resolved.
    resolved: std::collections::HashMap<AttemptToken, std::time::Instant>,
}

impl HostResolutions {
    /// Completes one attempt and retains a bounded success record.
    fn complete(&mut self, token: AttemptToken, succeeded: bool) {
        self.unfinished.retain(|(candidate, _)| *candidate != token);
        if !succeeded {
            return;
        }
        self.resolved.insert(token, std::time::Instant::now());
        if self.resolved.len() > MAX_RESOLVED_PER_HOST {
            let oldest = self
                .resolved
                .iter()
                .min_by_key(|(_, finished)| **finished)
                .map(|(candidate, _)| *candidate);
            if let Some(oldest) = oldest {
                self.resolved.remove(&oldest);
            }
        }
    }
}

impl ResolutionTracker {
    /// A tracker whose marks expire after `ttl`.
    ///
    /// A zero TTL expires every mark at once: the shape a test needs to
    /// observe the expiry without waiting for it (#2784).
    #[must_use]
    pub fn with_ttl(ttl: std::time::Duration) -> Self {
        Self {
            marks: std::sync::Mutex::new(std::collections::HashMap::new()),
            ttl,
        }
    }

    /// Mark a resolution as started for `host`.
    ///
    /// The returned guard reports the resolution's end. A resolution that
    /// COMPLETES leaves the unfinished set; one that was ABANDONED stays in it,
    /// since the abandonment is the evidence (#2784). Without an installed
    /// attempt scope, the mark receives a fallback token and is foreign to
    /// every unscoped classifier call.
    #[cfg(test)]
    pub fn begin(&self, host: &str) -> ResolutionGuard<'_> {
        self.begin_for(host, current_attempt_token())
    }

    /// Mark a resolution as started for `host`, under an EXPLICIT token.
    ///
    /// The token travels WITH the resolution instead of being read from the
    /// ambient scope: the resolver is entered from the connect path, and the
    /// resolution may be polled outside the scope that carries the attempt.
    /// The attempt's own token is what lets the failure site recognise the
    /// mark as its own (#2825).
    pub fn begin_for(&self, host: &str, token: Option<AttemptToken>) -> ResolutionGuard<'_> {
        let token = token.unwrap_or_default();
        let started = std::time::Instant::now();
        let mut marks = self
            .marks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.drop_expired(&mut marks);
        let host_marks = marks.entry(host.to_owned()).or_default();
        host_marks.unfinished.push((token, started));
        // Bounded: only the most recent unfinished resolutions are evidence
        // worth keeping.
        if host_marks.unfinished.len() > MAX_MARKS_PER_HOST {
            let excess = host_marks.unfinished.len() - MAX_MARKS_PER_HOST;
            host_marks.unfinished.drain(..excess);
        }
        self.enforce_host_cap(&mut marks);
        ResolutionGuard {
            tracker: self,
            host: host.to_owned(),
            token,
            completed: false,
        }
    }

    /// The state of the resolutions for `host`, from this attempt's point of view.
    ///
    /// `request_started` remains in the signature for callers that already
    /// track the request lifecycle; attribution now depends on attempt identity
    /// rather than comparing completion and start times.
    ///
    /// The branches are ordered deliberately: this attempt's unfinished mark
    /// wins first, then its success preserves the classifier's cause, then a
    /// foreign unfinished mark degrades to `unknown`. Foreign successes never
    /// veto this attempt's unfinished mark. With no attempt scope, every live
    /// unfinished mark is foreign.
    #[must_use]
    pub fn state(&self, host: &str, _request_started: std::time::Instant) -> ResolutionState {
        let marks = self
            .marks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let current = current_attempt_token();
        // 1) THIS attempt's own unfinished resolution, for this host.
        if let Some(host_marks) = marks.get(host) {
            if current.is_some_and(|token| {
                host_marks
                    .unfinished
                    .iter()
                    .any(|(candidate, started)| *candidate == token && started.elapsed() < self.ttl)
            }) {
                return ResolutionState::ThisRequest;
            }
        }
        // 1') THIS attempt's own unfinished resolution, for ANY host.
        //
        // The host is an INDEX, not the identity. A redirect hop resolves under
        // the HOP's host, while the transport error only carries the ORIGINAL
        // request's URI (wreq decorates it at the outermost layer), so the hop
        // would never be consulted by host. The attempt's own mark is the
        // evidence that survives that (#2825).
        if current.is_some_and(|token| self.any_unfinished(&marks, token)) {
            return ResolutionState::ThisRequest;
        }
        let Some(host_marks) = marks.get(host) else {
            return ResolutionState::None;
        };
        // 2) THIS attempt's own successful resolution preserves the
        //    classifier's cause.
        if current.is_some_and(|token| {
            host_marks
                .resolved
                .get(&token)
                .is_some_and(|finished| finished.elapsed() < self.ttl)
        }) {
            return ResolutionState::None;
        }
        // 3) A FOREIGN unfinished mark for the same host leaves the cause
        //    undecided.
        if host_marks
            .unfinished
            .iter()
            .any(|(token, started)| Some(*token) != current && started.elapsed() < self.ttl)
        {
            return ResolutionState::OtherRequest;
        }
        ResolutionState::None
    }

    /// Whether THIS attempt has an unfinished resolution for ANY host.
    ///
    /// The scan is bounded by [`MAX_TRACKED_HOSTS`] and only runs on the
    /// failure path, where the mutex is already held.
    fn any_unfinished(
        &self,
        marks: &std::collections::HashMap<String, HostResolutions>,
        token: AttemptToken,
    ) -> bool {
        marks.values().any(|host| {
            host.unfinished
                .iter()
                .any(|(candidate, started)| *candidate == token && started.elapsed() < self.ttl)
        })
    }

    /// Drop the marks that are no longer evidence, and the hosts left with
    /// nothing at all.
    fn drop_expired(&self, marks: &mut std::collections::HashMap<String, HostResolutions>) {
        let ttl = self.ttl;
        marks.retain(|_, host| {
            host.unfinished
                .retain(|(_, started)| started.elapsed() < ttl);
            host.resolved.retain(|_, finished| finished.elapsed() < ttl);
            !host.unfinished.is_empty() || !host.resolved.is_empty()
        });
    }

    /// Keep the tracker within [`MAX_TRACKED_HOSTS`].
    ///
    /// Hosts without unfinished evidence go first; otherwise the host whose
    /// oldest unfinished mark is oldest goes. Losing a host can only COST an
    /// attribution — never invent one.
    fn enforce_host_cap(&self, marks: &mut std::collections::HashMap<String, HostResolutions>) {
        while marks.len() > MAX_TRACKED_HOSTS {
            let victim = marks
                .iter()
                .min_by_key(|(_, host)| match host.unfinished.first() {
                    Some((_, oldest)) => (1u8, *oldest),
                    None => (0u8, std::time::Instant::now()),
                })
                .map(|(host, _)| host.clone());
            let Some(victim) = victim else {
                break;
            };
            marks.remove(&victim);
            tracing::debug!(
                host = %victim,
                tracked_hosts = marks.len(),
                "resolution tracker dropped a host to stay bounded"
            );
        }
    }

    /// How many hosts the tracker currently holds.
    #[cfg(test)]
    #[must_use]
    pub fn tracked_hosts(&self) -> usize {
        let marks = self
            .marks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        marks.len()
    }

    /// How many unfinished marks the tracker holds for `host`.
    #[cfg(test)]
    #[must_use]
    pub fn unfinished_marks(&self, host: &str) -> usize {
        self.mark_counts(host).0
    }

    /// How many successful resolution marks the tracker holds for `host`.
    #[cfg(test)]
    #[must_use]
    pub fn resolved_marks(&self, host: &str) -> usize {
        self.mark_counts(host).1
    }

    /// The (unfinished, resolved) mark counts the tracker holds for `host`.
    #[cfg(test)]
    fn mark_counts(&self, host: &str) -> (usize, usize) {
        let marks = self
            .marks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        marks
            .get(host)
            .map_or((0, 0), |host| (host.unfinished.len(), host.resolved.len()))
    }
}

/// Tracks one resolution, from the moment it starts to the moment it ends.
#[derive(Debug)]
pub struct ResolutionGuard<'a> {
    tracker: &'a ResolutionTracker,
    host: String,
    token: AttemptToken,
    completed: bool,
}

impl ResolutionGuard<'_> {
    /// Record that the resolution COMPLETED, successfully or not.
    ///
    /// A completed resolution leaves the unfinished set. A successful one also
    /// records this attempt's answer so its later connect failure keeps the
    /// classifier's own cause (#2784).
    pub fn finished(&mut self, succeeded: bool) {
        self.completed = true;
        let mut marks = self
            .tracker
            .marks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.tracker.drop_expired(&mut marks);
        if let Some(host_marks) = marks.get_mut(&self.host) {
            host_marks.complete(self.token, succeeded);
        }
    }
}

impl Drop for ResolutionGuard<'_> {
    fn drop(&mut self) {
        // Nothing to do: a resolution that COMPLETED already left the tracker
        // in `finished`, and one that was ABANDONED (the client gave up waiting
        // for the name) leaves its mark behind on purpose — that abandonment is
        // exactly the evidence the marker exists for (#2784). The marks are
        // bounded by `begin()`.
    }
}

/// The process-wide tracker of the resolutions in flight.
///
/// The resolver marks it and the failure sites read it, so both sides agree on
/// WHICH request a hung resolution belongs to (#2784).
pub fn resolution_tracker() -> &'static ResolutionTracker {
    static TRACKER: std::sync::LazyLock<ResolutionTracker> =
        std::sync::LazyLock::new(ResolutionTracker::default);
    &TRACKER
}

/// Refine a connect-phase cause with what the resolver knows.
///
/// A timeout while the name is still being resolved is a RESOLUTION failure,
/// not a connect one: the SYN was never sent. A resolution that belongs to
/// another request leaves the cause undecided, and `unknown` is the honest
/// answer (#2784).
#[must_use]
pub fn refine_connect_cause(
    cause: NetworkCause,
    host: &str,
    request_started: std::time::Instant,
    connect_phase: bool,
) -> NetworkCause {
    // Only the CONNECT phase can be a resolution failure, and only two causes
    // can be refined: a connect timeout, and an UNCLASSIFIED connect failure.
    // The second one matters: a hung resolver produces a connect deadline whose
    // chain carries no `io::Error` (the resolution never came back, so nothing
    // was ever wrapped) and wreq does not even call it a timeout — the
    // classifier alone cannot tell it from anything else. The marker can.
    if !connect_phase {
        return cause;
    }
    if !matches!(cause, NetworkCause::ConnectTimeout | NetworkCause::Unknown) {
        return cause;
    }
    match resolution_tracker().state(host, request_started) {
        ResolutionState::ThisRequest => NetworkCause::DnsResolution,
        ResolutionState::OtherRequest => NetworkCause::Unknown,
        ResolutionState::None => cause,
    }
}

#[cfg(test)]
mod tests;
