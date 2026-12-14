//! Three-path equality guard for the user-agent fallback pool (S4, #3491).
//!
//! The pool must be reachable through exactly one definition and every
//! public access path must return the identical vector: the inherent
//! [`UserAgentCache::fallback_agents`], the
//! [`UserAgentProvider`](crate::domain::user_agent::UserAgentProvider) trait
//! method, and the domain free fn.

use super::UserAgentCache;
use crate::domain::user_agent::UserAgentProvider;

#[test]
fn three_public_access_paths_yield_identical_pools() {
    let via_inherent = UserAgentCache::fallback_agents();
    let cache = UserAgentCache;
    let via_trait = <UserAgentCache as UserAgentProvider>::fallback_agents(&cache);
    let via_domain_fn = crate::domain::user_agent::fallback_agents();

    assert_eq!(
        via_inherent, via_trait,
        "inherent and trait paths must return the same pool"
    );
    assert_eq!(
        via_inherent, via_domain_fn,
        "inherent and domain free-fn paths must return the same pool"
    );
    assert_eq!(via_inherent.len(), 7, "canonical pool size is pinned");
}
