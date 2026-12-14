//! Lifecycle accessors of the crawl engine — the cancellation handle a caller
//! fires to abort a run, and the run-scope rate limiter an owner adopts before
//! `run` spawns its first task.
//!
//! Extracted from `lifecycle.rs` so the lifecycle file stays under the
//! ~500-line rule: a pure move, no behaviour change.

use tokio_util::sync::CancellationToken;

use super::Engine;
use crate::application::rate_limiter::SharedRateLimiter;

impl Engine {
    /// Clone of the engine's cancellation token (#509).
    ///
    /// Fire it to abort workers blocked on rate-limit or resource-governor
    /// waits and unblock [`run`](Self::run)'s drain — the same effect as a
    /// signal-driven shutdown, without an OS signal.
    #[must_use]
    pub fn cancel_handle(&self) -> CancellationToken {
        self.cancel_token.clone()
    }

    /// Adopt a run-scope shared rate limiter (#1428).
    ///
    /// Replaces the per-engine bucket `from_session` minted so `--delay-ms`
    /// paces across the engines of one run instead of granting every engine
    /// a fresh burst. Must be called before [`run`](Self::run) spawns any
    /// task, so no worker ever observes the minted bucket.
    pub(crate) fn set_shared_limiter(&mut self, limiter: SharedRateLimiter) {
        self.rate_limiter = limiter;
    }
}
