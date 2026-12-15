//! Tests for the `UserAgentProvider` trait defaults (S3, #3491).
//!
//! The trait default must delegate to the single canonical pool
//! ([`fallback_agents`](super::fallback_agents)) so it can never diverge
//! from the inherent infrastructure method (the historical 3-entry default
//! without Firefox and `(KHTML, like Gecko)` entries is gone).

use super::UserAgentProvider;
use crate::domain::user_agent::fallback_agents;

/// Minimal provider exercising the trait default bodies.
struct DefaultProvider;

impl UserAgentProvider for DefaultProvider {
    fn load(&self) -> Vec<String> {
        Vec::new()
    }
}

#[test]
fn trait_default_delegates_to_canonical_pool() {
    let provider = DefaultProvider;
    let via_trait = provider.fallback_agents();
    let canonical = fallback_agents();

    assert_eq!(
        via_trait, canonical,
        "trait default must equal the canonical domain pool"
    );
    assert_eq!(via_trait.len(), 7, "canonical pool size is pinned");
    assert!(
        via_trait.iter().any(|ua| ua.contains("Firefox/123.0")),
        "canonical pool keeps the Firefox entries"
    );
    assert!(
        via_trait
            .iter()
            .all(|ua| ua.contains("(KHTML, like Gecko)") || ua.contains("Firefox/")),
        "every entry is a full Chrome (KHTML) or Firefox user agent"
    );
}

#[test]
fn trait_pick_random_delegates_to_canonical_picker() {
    let provider = DefaultProvider;
    assert!(
        provider.pick_random(&[]).is_none(),
        "empty pool must yield None (#1109)"
    );
    let pool: Vec<String> = fallback_agents();
    let picked = provider.pick_random(&pool);
    assert!(picked.is_some(), "non-empty pool yields a pick");
    let picked = picked.unwrap_or_default();
    assert!(pool.contains(&picked));
}
