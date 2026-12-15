//! Process-scoped identity for one resolution attempt.

use std::sync::atomic::{AtomicU64, Ordering};

/// Identifies one attempt without reusing the request-wide correlation ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct AttemptToken(u64);

impl AttemptToken {
    /// Allocates a fresh token using one relaxed atomic operation.
    #[must_use]
    pub(crate) fn new() -> Self {
        static NEXT_TOKEN: AtomicU64 = AtomicU64::new(1);
        Self(NEXT_TOKEN.fetch_add(1, Ordering::Relaxed))
    }
}

impl Default for AttemptToken {
    fn default() -> Self {
        Self::new()
    }
}

tokio::task_local! {
    /// Token installed around the transport attempt being polled.
    pub(crate) static CURRENT_ATTEMPT: AttemptToken;
}

/// Returns the current token, or `None` when the caller installed no scope.
pub(crate) fn current_attempt_token() -> Option<AttemptToken> {
    CURRENT_ATTEMPT.try_with(|token| *token).ok()
}
