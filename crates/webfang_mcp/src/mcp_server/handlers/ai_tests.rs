/// Test helper: build an `McpUrl` from a KNOWN-VALID http(s) string.
fn vu(s: &str) -> crate::mcp_server::params::McpUrl {
    s.parse().expect("test url must be valid http(s)")
}

use super::*;
use crate::mcp_server::handlers::test_support::{self, result_text};
use crate::mcp_server::state::McpState;
use rmcp::handler::server::wrapper::Parameters;

use serial_test::serial;
use tempfile::TempDir;

/// REQ-02/04 contract: `provenance::neutralized_error` produces a `CallToolResult` that
/// serializes with `isError:true` and carries the exact Spanish text —
/// never a protocol error, never a false success. Mirrors the slice-1
/// export-handler test (export.rs).
#[test]
fn honest_error_sets_is_error_and_spanish_text() {
    let result = provenance::neutralized_error("funcionalidad no disponible: prueba");

    // Serialize exactly as the MCP transport would, then assert the honest
    // error contract: isError:true plus the Spanish message.
    let json = serde_json::to_value(&result).expect("CallToolResult must serialize");
    assert_eq!(
        json.get("isError").and_then(|v| v.as_bool()),
        Some(true),
        "neutralized_error must set isError:true, got: {json}"
    );
    let text = json
        .get("content")
        .and_then(|c| c.as_array())
        .and_then(|arr| arr.first())
        .and_then(|first| first.get("text"))
        .and_then(|t| t.as_str())
        .unwrap_or_default();
    assert!(
        text.contains("funcionalidad no disponible"),
        "honest Spanish error text expected, got: {text}"
    );
}

/// Build a default handler (no cleaner / embedding ports injected) backed by
/// a real DI container. Unit tests wire no embedding provider, so the
/// cleaner and embedding ports are `None` — exactly the branch these tests
/// exercise (honest configuration errors, no provider needed).
///
/// The robots fetcher is dropped for determinism (#705/#749): with
/// `None`, the robots gate is no-op and never touches the network against
/// the real hosts these validation tests use; tests that exercise
/// enforcement wire a fetcher explicitly (see the #749 robots tests).
async fn test_handler() -> (McpHandler, TempDir) {
    let (mut state, tmp) = test_state().await;
    state.robots_fetcher = None;
    (McpHandler::new(state), tmp)
}

/// Shared state construction for `test_handler` (kept in one place so the
/// baseline stays identical). The `TempDir` is returned so the caller
/// keeps the configured `output_dir` alive.
///
/// Robots-enforcement tests use the shared
/// [`test_support::test_handler_with_robots_and_no_ssrf`] fixture
/// instead of a local robots handler (issue #1885).
async fn test_state() -> (McpState, TempDir) {
    let tmp = TempDir::new().expect("create temp dir");
    let container = test_support::container(&tmp).await;
    (McpState::new(container), tmp)
}

/// REQ-03 / #1116: a malformed URL is now unrepresentable — `McpUrl`
/// rejects it during deserialization (rmcp maps that to -32602), so the
/// handler can never even be entered with a bad URL.
#[test]
fn semantic_cleaner_invalid_url_is_unrepresentable() {
    let res = serde_json::from_value::<ScrapeUrlParams>(serde_json::json!({
        "url": "not a url"
    }));
    assert!(
        res.is_err(),
        "invalid URL must fail to deserialize: {res:?}"
    );
}

/// REQ-02: a valid URL with no cleaner injected (no provider configured)
/// maps to an honest Spanish `isError:true` envelope — never a false
/// success.
#[tokio::test]
#[serial] // WEBFANG_MCP_DISABLE_SSRF is process-global — see scraping.rs
async fn semantic_cleaner_no_cleaner_is_honest_feature_error() {
    // #749 made SSRF/robots gates run before the cleaner check; keep this
    // feature-gated test hermetic (offline) by disabling the SSRF probe —
    // the robots gate is already a no-op in `test_handler`. EnvGuard
    // restores the original on drop, so the "1" cannot leak into sibling
    // tests in a shared process (#1126).
    let _guard = webfang_test_utils::EnvGuard::with(&[(
        webfang_core::domain::ssrf_guard::WEBFANG_MCP_DISABLE_SSRF_ENV,
        "1",
    )]);
    let (handler, _tmp) = test_handler().await;
    let res = handler
        .semantic_cleaner(Parameters(ScrapeUrlParams {
            url: vu("https://example.com/article"),
        }))
        .await
        .expect("semantic_cleaner returns Ok with honest error");
    let json = serde_json::to_value(&res).expect("CallToolResult serializes");
    assert_eq!(
        json.get("isError").and_then(|v| v.as_bool()),
        Some(true),
        "missing cleaner must set isError:true, got: {json}"
    );
    let text = result_text(&res);
    assert!(
        text.contains("limpieza semántica")
            && text.contains("--embedding-provider")
            && text.contains("WEBFANG_EMBEDDING_PROVIDER"),
        "Spanish provider-configuration message expected, got: {text}"
    );
}

/// #749: a robots-disallowed URL is rejected with an honest `robots.txt`
/// error BEFORE the page fetch — even without a cleaner, since the robots
/// gate precedes the cleaner-presence check (site policy is independent
/// of local feature state).
#[cfg_attr(miri, ignore)] // real network stack via wreq — unsupported by Miri
#[tokio::test]
#[serial]
async fn semantic_cleaner_robots_disallowed_errors_before_fetch_and_cleaner_check() {
    // Shared robots harness (test_support): both SSRF hatches off, a
    // robots-fetcher handler, and wiremock serving the canonical
    // `/robots.txt` (`Disallow: /private`). Both hatches are required so
    // the denial comes from real rules, not an SSRF short-circuit
    // (F-06 + F-32, #1217, #1301); the guard restores them on drop so
    // the "1"s cannot leak into sibling tests (#1126).
    let (handler, _tmp, _guard, server) =
        test_support::test_handler_with_robots_and_no_ssrf().await;

    let res = handler
        .semantic_cleaner(Parameters(ScrapeUrlParams {
            url: vu(&format!("{}/private/page", server.uri())),
        }))
        .await
        .expect("semantic_cleaner returns Ok with honest error");

    let json = serde_json::to_value(&res).expect("CallToolResult serializes");
    assert_eq!(
        json.get("isError").and_then(|v| v.as_bool()),
        Some(true),
        "robots denial must set isError:true, got: {json}"
    );
    let text = result_text(&res);
    assert!(
        text.contains("robots.txt"),
        "error text must report the robots.txt denial, got: {text}"
    );
    let requests = server
        .received_requests()
        .await
        .expect("request recording is enabled");
    let robots_hits = requests
        .iter()
        .filter(|r| r.url.path() == "/robots.txt")
        .count();
    let page_hits = requests
        .iter()
        .filter(|r| r.url.path() != "/robots.txt")
        .count();
    // The denial must come from real robots rules, not from a pre-fetch
    // short-circuit that also happens to issue no page request. Exactly one
    // robots.txt fetch per domain is the #794 single-flight invariant.
    assert_eq!(
        robots_hits, 1,
        "robots rules must actually be consulted before the denial"
    );
    assert_eq!(page_hits, 0, "the robots gate must block the page fetch");
}

/// `search_obsidian` with no embedding port injected maps to an honest
/// Spanish `isError:true` envelope (provider-configuration path).
#[tokio::test]
async fn search_obsidian_no_embedding_is_honest_feature_error() {
    let (handler, _tmp) = test_handler().await;
    let res = handler
        .search_obsidian(Parameters(SearchObsidianParams {
            query: "rust async".to_string(),
            vault_path: None,
            limit: None,
        }))
        .await
        .expect("search_obsidian returns Ok with honest error");
    let json = serde_json::to_value(&res).expect("CallToolResult serializes");
    assert_eq!(
        json.get("isError").and_then(|v| v.as_bool()),
        Some(true),
        "missing embedding port must set isError:true, got: {json}"
    );
    let text = result_text(&res);
    assert!(
        text.contains("búsqueda semántica")
            && text.contains("--embedding-provider")
            && text.contains("WEBFANG_EMBEDDING_PROVIDER"),
        "Spanish provider-configuration message expected, got: {text}"
    );
}

/// `build_router` returns the AI-tool partial router without panicking.
#[test]
fn build_router_returns_ai_router() {
    let router = build_router();
    // Non-ZST assert keeps the value live and confirms the function ran.
    assert!(std::mem::size_of_val(&router) > 0);
}
