//! Unit tests for the MCP server composition roots and the dispatch
//! (`mcp_server`), moved out of `mod.rs` by #3203 (S4) so the file keeps
//! room for the deadline wiring. The tests themselves are unchanged.

use super::*;

/// #1294 NS-01: the helper must hand out the REAL inspector, not a stub.
///
/// `NoOpInspector` answers every suggestion with an empty vec, so a
/// non-empty near-miss list is what separates "wired" from "wired with
/// something that does nothing". The per-binary tests check the wiring; this
/// checks the thing being wired.
#[test]
fn default_dom_inspector_reports_near_miss_suggestions() {
    let inspector = default_dom_inspector();
    let document = scraper::Html::parse_document(
        r#"<html><body>
               <div class="article-body"><p class="article-title">content</p></div>
             </body></html>"#,
    );

    let suggestions = inspector.suggest(&document, ".article-body");
    assert!(
        !suggestions.is_empty(),
        "the production inspector must produce selector suggestions"
    );
    assert!(
        inspector.inspect(&document).element_count > 0,
        "the production inspector must produce a non-empty DOM report"
    );
}

/// #1120: the server composition root must never hand out the legacy
/// unbounded (`usize::MAX`) downloader — the cache bound is the same
/// budget-derived value the CLI orchestrator uses.
#[test]
fn build_shared_downloader_is_bounded() {
    use webfang_core::adapters::downloader::asset_cache_capacity;
    use webfang_core::domain::budget::{detector::SystemDetector, BudgetModel, BudgetOverrides};

    let downloader = build_shared_downloader().expect("downloader builds");
    let expected = asset_cache_capacity(
        BudgetModel::build(BudgetOverrides::default(), &SystemDetector)
            .asset()
            .get(),
    );

    assert_ne!(
        downloader.asset_cache_capacity(),
        usize::MAX,
        "long-lived server must not use the unbounded legacy cache"
    );
    assert_eq!(downloader.asset_cache_capacity(), expected);
}

/// #1300: BOTH transports share one composition root, so the stdio
/// server gets the same bounded shared downloader as HTTP — the #1120
/// pool churn cannot return on any transport that composes through the
/// helper. Export roots and the documented inspector boundary are
/// pinned alongside.
#[tokio::test]
async fn build_mcp_state_shares_bounded_downloader_and_export_roots() {
    let container = std::sync::Arc::new(build_container().await.expect("container boots"));
    let roots = vec![std::path::PathBuf::from("/tmp/webfang-test-export-roots")];

    let state = build_mcp_state(container, roots.clone()).expect("state composes");

    let downloader = state
        .downloader
        .as_ref()
        .expect("composition root must inject the shared bounded downloader");
    assert_ne!(
        downloader.asset_cache_capacity(),
        usize::MAX,
        "long-lived server must not use the unbounded legacy cache"
    );
    assert_eq!(state.allowed_export_roots, roots.into());
    // The inspector is intentionally not wired here: MCP production
    // wiring is #1294 (NS-01 / slice D) for both transports.
    assert!(state.inspector.is_none());
}

/// Contract guard for #1123: `build_container` propagates the typed
/// construction error as `Err` instead of aborting the process with a
/// `panic!`. Against the pre-fix signature (`-> Container`) this test does
/// not compile (`is_ok` does not exist on `Container`) — that compile
/// failure on main is the reproduction evidence that the panic-as-error
/// handling contract existed. The panic itself is defensive: probes with
/// hostile proxy env vars showed `Container::from_config` cannot fail from
/// the binaries' default config, so no runtime repro is reachable.
#[tokio::test]
async fn build_container_returns_result_and_boots_with_default_config() {
    let result = build_container().await;
    assert!(
        result.is_ok(),
        "default config must produce a valid container, got Err: {:?}",
        result.err().map(|e| e.to_string())
    );
}
