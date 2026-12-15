//! User-agent pool for WAF-evasion fetches.
//!
//! The pool is the hardcoded fallback list below, kept current by
//! maintainers alongside the Chrome TLS emulation profiles. UA provisioning
//! is deliberately pure and offline: the dormant network fetch to
//! `raw.githubusercontent.com` was removed in #1827 — no production path
//! ever called it (rotation reads the hardcoded pool), so webfang contacts
//! no third party to obtain user agents.
//!
//! # Examples
//!
//! ```
//! use webfang_core::infrastructure::user_agent::UserAgentCache;
//!
//! let agents = UserAgentCache::fallback_agents();
//! assert!(!agents.is_empty());
//! ```

/// Marker type for the user-agent pool API surface.
///
/// Historically this type carried a TTL cache and a network fetch from a
/// third-party list; both were removed (#1827) because no production path
/// ever called them — rotation reads the hardcoded pool. The type remains
/// so `UserAgentCache::fallback_agents()` and the `UserAgentProvider` impl
/// keep their call sites and re-exports stable.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UserAgentCache;

impl UserAgentCache {
    /// Fallback pool — delegates to the single canonical definition in
    /// [`crate::domain::user_agent::fallback_agents`] (#3491).
    ///
    /// This inherent method, the `UserAgentProvider` trait impl and the
    /// domain free fn all return the SAME 7-entry list (pinned by the
    /// three-path equality test): production rotation (`WreqDownloader`)
    /// and the `UserAgentProvider` port read one pool. Keeping it hardcoded
    /// keeps every fetch path offline and makes the rotation pool
    /// deterministic in tests.
    pub fn fallback_agents() -> Vec<String> {
        crate::domain::user_agent::fallback_agents()
    }
}

/// Random- UA picker — re-export of the single canonical definition in
/// [`crate::domain::user_agent::get_random_user_agent_from_pool`] (#3491).
///
/// # Arguments
///
/// * `pool` - Slice of user agent strings
///
/// # Returns
///
/// `Some` with a randomly selected user agent string, or `None` when the
/// pool is empty (#1109: the old unguarded `random_range(0..0)` + index
/// panicked and aborted the calling task).
///
/// # Examples
///
/// ```
/// use webfang_core::infrastructure::user_agent::get_random_user_agent_from_pool;
///
/// let agents = vec!["Chrome/131".to_string(), "Firefox/123".to_string()];
/// let ua = get_random_user_agent_from_pool(&agents).expect("non-empty pool");
/// assert!(ua == "Chrome/131" || ua == "Firefox/123");
/// ```
pub use crate::domain::user_agent::get_random_user_agent_from_pool;

// Domain port shim — preserves `webfang_core::infrastructure::user_agent::*` API
pub use crate::domain::user_agent::{
    fallback_agents as domain_fallback_agents,
    get_random_user_agent_from_pool as domain_get_random, UserAgentPool, UserAgentProvider,
};

impl crate::domain::user_agent::UserAgentProvider for UserAgentCache {
    fn load(&self) -> Vec<String> {
        Self::fallback_agents()
    }
}

#[cfg(test)]
#[path = "user_agent_tests.rs"]
mod equality_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fallback_agents_chrome_version() {
        let agents = UserAgentCache::fallback_agents();
        assert!(!agents.is_empty());
        for agent in &agents {
            assert!(
                agent.contains("Chrome/13") || agent.contains("Firefox/"),
                "Agent '{agent}' should contain Chrome/13x or Firefox/"
            );
        }
    }

    #[test]
    fn test_fallback_agents_are_unique() {
        let agents = UserAgentCache::fallback_agents();
        let mut unique_agents = agents.clone();
        unique_agents.sort();
        unique_agents.dedup();
        assert_eq!(
            agents.len(),
            unique_agents.len(),
            "Fallback agents should be unique"
        );
    }

    #[test]
    fn test_get_random_user_agent_from_pool() {
        let pool = vec!["Agent1".to_string(), "Agent2".to_string()];
        let ua = get_random_user_agent_from_pool(&pool).expect("non-empty pool");
        assert!(ua == "Agent1" || ua == "Agent2");
    }

    /// Reproduction guard for #1109: an empty pool used to panic inside
    /// `random_range(0..0)`. The test compiles against both signatures
    /// (`let _` binds `String` or `Option<String>` alike): it panicked on
    /// unmodified main; the strengthened assertion pins the `None` contract.
    #[test]
    fn empty_pool_does_not_panic() {
        let ua = get_random_user_agent_from_pool(&[]);
        assert_eq!(ua, None, "empty pool must yield None, never a panic");
    }
}
