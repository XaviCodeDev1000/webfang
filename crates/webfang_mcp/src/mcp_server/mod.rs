//! MCP Server — Model Context Protocol bridge for AI agents
//!
//! Exposes the scraper tools across 9 categories via Streamable HTTP — the
//! exact number is [`mcp_tool_count`], derived from the router itself.
//! Architecture:
//! - `state.rs` — McpState with embedded Container + per-category semaphores
//! - `server.rs` — Axum router + StreamableHttpService setup
//! - `handlers/` — 9 handler modules (one per tool category)
//!
//! Backpressure: Each category has its own tokio::sync::Semaphore
//! to prevent resource exhaustion on constrained hardware.
//!
//! Error channels: which failure takes which of the three channels (JSON-RPC
//! protocol error, `isError: true` tool result, success-shaped diagnostic) is
//! published in `docs/src/mcp-error-contract.md` (#1613, EC-01). That table is
//! the contract — read it before adding a new error return here.

#[macro_use]
pub mod macros;
pub mod auth;
/// Which registered tools this build advertises without the cargo feature their
/// body needs, and the structured error that says so (#3296, T10 E14).
pub mod feature_gate;
pub mod handlers;
pub mod metrics;
// Crate-internal: the id-echoing panic containment layer and the JSON-RPC
// -32603 mapping it shares with the outer `CatchPanicLayer`. Its items are
// `pub(crate)`, so documenting the module as `pub` would make its docs public
// documentation linking to private items (rustdoc
// `private_intra_doc_links`, denied by CI).
pub(crate) mod panic_containment;
pub mod panic_hook;
pub mod params;
pub mod provenance;
// Crate-internal: the gate's items are `pub(crate)`, so documenting the
// module as `pub` would make its docs public documentation linking to
// private items (rustdoc `private_intra_doc_links`, denied by CI).
pub(crate) mod path_gate;
pub mod schema_bridge;
pub mod server;
mod session_cookies;
pub mod ssrf;
pub mod state;
// Crate-internal: the env-gated panic probe is a test trigger, not API an
// integrator should reach for. See `handlers::build_tool_router` for the
// security posture and the registration site.
pub(crate) mod test_probe;
pub mod validation;

use futures::FutureExt;
use rmcp::handler::server::tool::ToolRouter;
use rmcp::handler::server::ServerHandler;
use rmcp::model::{CallToolResponse, ListToolsResult, ServerCapabilities, ServerConfig, Tool};
use rmcp::service::RequestContext;
use rmcp::{ErrorData as McpError, RoleServer};

use std::any::Any;
use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use webfang_core::di::ContainerExt;

use self::handlers::call_cancel::Supervised;
use self::handlers::ToolDeadlines;

pub use state::McpState;

/// Number of tools the registry advertises in this process.
///
/// DERIVED from the router itself (#1817, #S14): the figure is never written
/// down twice, so it cannot drift from the registry it describes. Every caller
/// that has to agree with the registry — the binaries' about text, the
/// provenance gate — reads it from here; the pin literal a human audits lives
/// in `tests/common/mcp_contract.rs` (`PINNED_TOOL_COUNT`), and
/// `tests/stdio_handshake.rs` verifies it over the wire, where a missing or
/// extra tool fails.
///
/// The env-gated panic probe (`WEBFANG_MCP_TEST_PANIC_TOOL`, #1626 PC-3) is
/// included only when it is registered, which requires a development build.
#[must_use]
pub fn mcp_tool_count() -> usize {
    handlers::build_tool_router().list_all().len()
}

/// Build a Container — fast container construction, no model resolution
/// happens here (#759).
///
/// This is used by both `mcp_server_http.rs` and `mcp_server_stdio.rs`
/// binaries to avoid code duplication. The AI wiring that used to run inside
/// this function (and block the MCP `initialize` handshake behind the hf_hub
/// model resolution) was performed lazily by [`spawn_ai_wiring`] after the
/// server starts serving (#759); that wiring is now a
/// no-op, because the local ONNX stack it resolved is gone.
///
/// # Errors
///
/// Returns the typed construction error (e.g. HTTP client setup failure) so
/// the calling binaries can log it and exit with a code instead of aborting
/// the process (#1123).
pub async fn build_container(
) -> Result<webfang_core::di::Container, Box<dyn std::error::Error + Send + Sync>> {
    let config = webfang_core::config::Config::default();
    let container = webfang_core::di::Container::from_config(config).await?;
    // The cookie-jar scope is server-level configuration read from the same
    // environment variable the CLI flag uses, resolved ONCE here so both
    // transports serve from an identically scoped client. `session` (the
    // default) gives every HTTP session its own jar and degenerates to the one
    // process jar wherever no `Mcp-Session-Id` exists — so stdio, which never
    // carries one, behaves exactly as it did under `shared`. Export
    // WEBFANG_COOKIE_JAR_SCOPE=shared for the process-wide jar.
    Ok(session_cookies::apply_configured_scope(container))
}

/// Build the shared asset `Downloader` for the long-lived MCP servers (#1120).
///
/// Single graph (#1149): built through the `Container` composition root, so
/// the bounded policy (capacity from the budget model's Asset tier) has one
/// home shared with the CLI ephemeral runs. The server process outlives any
/// single crawl, so it must NOT take the legacy unbounded `Downloader::new`
/// path (`usize::MAX` capacity disables the dedup-cache eviction).
///
/// # Errors
/// Propagates HTTP-client construction failures (`ScraperError::Config`).
pub fn build_shared_downloader(
) -> webfang_core::error::Result<webfang_core::adapters::downloader::Downloader> {
    webfang_core::application::container::Container::build_mcp_shared_asset_downloader()
}

/// Compose the shared [`McpState`] for the long-lived MCP servers.
///
/// Single composition root for BOTH transports (stdio and HTTP, #1300):
/// injecting the bounded shared downloader here makes pool reuse across
/// tool calls structural — a transport that forgets the call no longer
/// compiles against this helper. Previously the stdio binary built its
/// state without [`McpState::with_downloader`], so every
/// `download_assets` call re-created the connection pool and #1120's
/// churn persisted on that transport.
///
/// The DOM inspector is intentionally NOT wired here: MCP production
/// wiring of the inspector is #1294 (NS-01 / slice D), which owns the
/// verify-or-fix decision for both transports.
///
/// # Errors
/// Propagates [`build_shared_downloader`] failures
/// (`ScraperError::Config`).
pub fn build_mcp_state(
    container: std::sync::Arc<webfang_core::application::container::Container>,
    export_roots: Vec<std::path::PathBuf>,
) -> webfang_core::error::Result<McpState> {
    Ok(McpState::from_container(container)
        .with_downloader(std::sync::Arc::new(build_shared_downloader()?))
        .with_export_roots(export_roots))
}

/// Lazy AI port wiring — a NO-OP since the local stack was removed (#759).
///
/// The wiring this function used to start was ONNX-only: it resolved a
/// local Granite model through `hf_hub` and injected the cleaner's shared
/// engine + tokenizer as the vault-search embedding port. That stack is
/// gone — the `webfang_ai` crate and the `ai` Cargo feature it needed no
/// longer exist — so there is no local pool left to warm up and nothing
/// to inject.
///
/// The function is KEPT — with the same name, the same signature and the same
/// call sites — because the two MCP binaries call it unconditionally and
/// because the AI TOOLS are registered in every configuration: `semantic_cleaner`
/// and `search_obsidian` keep answering with their honest Spanish
/// "funcionalidad no disponible" error, exactly as a non-`ai` build always
/// did. The tool list and the provenance wrapping are therefore unchanged.
///
/// Wiring the remote `EmbeddingPort` into the daemon is NOT done here: it
/// would be a NEW capability in the default build (the daemon would start
/// answering these tools where it has always answered "not available"), and
/// the daemon has no per-run argv to resolve a provider id with. That is a
/// product decision beyond the local-stack removal scope.
pub fn spawn_ai_wiring(_container: Arc<webfang_core::application::container::Container>) {}

/// The DOM inspector every MCP server instance ships with (#1294 NS-01).
///
/// `McpState::inspector` defaults to `None` (`state.rs:164`) and no MCP
/// composition root ever set one, while the scrape handlers pass
/// `state.inspector.as_deref()` straight into the scrape use case
/// (`handlers/scraping.rs:155`). The CLI has wired [`DefaultDomInspector`] in
/// production since that port landed (`webfang_cli/src/main.rs:428`), so every
/// CSS-selector diagnostic — the DOM structure report and the near-miss
/// suggestions — silently degraded to "no diagnostics" for MCP clients only.
///
/// One shared constructor keeps both transports on the same implementation, the
/// way [`build_shared_downloader`] keeps the asset-download policy shared.
///
/// [`DefaultDomInspector`]: webfang_core::infrastructure::scraper::dom_inspector::DefaultDomInspector
#[must_use]
pub fn default_dom_inspector() -> Arc<dyn webfang_core::domain::DomInspectorPort> {
    Arc::new(webfang_core::infrastructure::scraper::dom_inspector::DefaultDomInspector::new())
}

/// Main MCP handler struct.
///
/// Holds the application state and combined tool router.
/// All the tools are registered via `#[tool]` attributes
/// in the handler submodules; [`mcp_tool_count`] is how many.
#[derive(Clone)]
pub struct McpHandler {
    /// Shared application state (DI container + semaphores)
    pub state: McpState,
    /// Combined tool router from all 9 categories
    pub tool_router: ToolRouter<Self>,
    /// The cookie scope of THIS handler's MCP session.
    ///
    /// The transport builds one handler per session, so a binding made here
    /// lives exactly as long as the session does: the first request carrying a
    /// `Mcp-Session-Id` binds it, and dropping the handler (a closed session, a
    /// keep-alive-reaped one, a disconnected client) releases the session's jar.
    session_cookies: session_cookies::SessionCookieScope,
    /// Where ONE tool call's budget comes from (#3203, T15b; #3253).
    ///
    /// The number is the TOOL's own declaration (`handlers::tool_budget`), never
    /// one server-wide value: `crawl_site` legitimately runs for minutes and
    /// `validate_url` for microseconds, so a single number ends the crawl — the
    /// regression #3253 fixes. The only global input is the documented
    /// `WEBFANG_MCP_TOOL_DEADLINE_SECS` override, which caps or disables the
    /// table without replacing it.
    ///
    /// Enforcement stays in [`McpHandler::call_tool`] — the single dispatch
    /// choke point — and stays cooperative: `server.rs` still mounts
    /// `ServerOptions::request_timeout_secs` as a `tower_http::TimeoutLayer`,
    /// and its own comment records why that cannot be the whole answer: the
    /// layer bounds the REQUEST future, and once rmcp has answered with an SSE
    /// stream the tool keeps running past it.
    tool_deadlines: ToolDeadlines,
}

impl McpHandler {
    /// Create a new MCP handler with the given state.
    pub fn new(state: McpState) -> Self {
        Self {
            state,
            tool_router: handlers::build_tool_router(),
            session_cookies: session_cookies::SessionCookieScope::default(),
            tool_deadlines: ToolDeadlines::from_environment(),
        }
    }

    /// The HTTP client every fetch of this tool call must go through.
    ///
    /// A bound session's own port when the scope keeps per-session jars (see
    /// `session_cookies`); the container's shared facade otherwise, which is
    /// the documented fallback for a request that carries no
    /// `Mcp-Session-Id` — the `initialize` call, a stateless transport and every
    /// stdio run.
    pub fn http_client(&self) -> Arc<dyn webfang_core::domain::ports::HttpClientPort> {
        self.session_cookies
            .port()
            .unwrap_or_else(|| self.state.container.http_client())
    }

    /// Create a new MCP handler from a caller-supplied [`ToolRouter`].
    ///
    /// Exists so tests can mount an extra tool on the REAL server composition
    /// (same router, same middleware stack, same transport) instead of
    /// simulating one. The production path never calls it: both composition
    /// roots go through [`McpHandler::new`], so the advertised tool surface
    /// cannot drift because of it.
    ///
    /// The F2 use is panic containment (#1611): a test tool whose body panics
    /// must be reachable through the real stack to prove the panic becomes a
    /// tool error instead of a dead session.
    pub fn with_tool_router(state: McpState, tool_router: ToolRouter<Self>) -> Self {
        Self {
            state,
            tool_router,
            session_cookies: session_cookies::SessionCookieScope::default(),
            tool_deadlines: ToolDeadlines::from_environment(),
        }
    }

    /// Replace the resolved per-tool budgets for this handler (#3253).
    ///
    /// A builder step rather than a constructor argument on purpose: both
    /// constructors keep their signatures, so every existing composition —
    /// stdio, the HTTP root, the test services — keeps compiling and resolves
    /// its budgets the same way, from the table plus the environment override.
    ///
    /// The seam exists for tests that must arm a budget the shipped defaults do
    /// not declare (`crawl_*` is unbounded on purpose): `ToolDeadlines::
    /// with_override` states it without mutating the process environment.
    #[must_use]
    pub fn with_tool_deadlines(mut self, deadlines: ToolDeadlines) -> Self {
        self.tool_deadlines = deadlines;
        self
    }
}

/// Render a panic payload as a SHORT string for the trace.
///
/// # What lands in the trace
///
/// This is the ONLY structured record of a contained panic on every transport,
/// so it must stand on its own on two axes:
///
/// - **Total.** A `panic_any` with a non-string type is legal, and the logger
///   must not panic while reporting a panic.
/// - **Bounded in the OUTPUT, cheaply.** A handler can panic with a megabyte of
///   buffered HTML in its message, so at most `MAX_CHARS` characters are kept
///   and the rest is dropped. The bound is applied while walking, not after:
///   counting the whole payload to decide whether to truncate cost as much as
///   logging it, and the cost is exactly what a panic wants to avoid (#1626,
///   PC-2).
///
/// # What it does NOT do
///
/// It is not a redaction layer, and it must not be described as one — the
/// earlier version of this doc called it "non-sensitive", which was false: the
/// payload is copied verbatim, and a panic message can embed request data, a URL
/// with credentials, or buffered page content. If a handler panics with a secret
/// in its message, the first 200 characters of it reach the trace. That is a
/// deliberate trade: an operator debugging a panic needs the message, and the
/// trace is the operator's own sink. The rule that follows from it is at the
/// call site — **never write a secret into a panic message** — not a
/// transformation this function performs.
///
/// It is also not the full record. The panic hook (`super::panic_hook`) adds the
/// panic LOCATION, and it is installed by [`start_mcp_server`] only — the stdio
/// transport does not install it, so on stdio the location is whatever the
/// default stderr hook prints and nothing more. Do not make a location-bearing
/// diagnosis depend on this function, and do not "upgrade" it to carry one.
///
/// [`start_mcp_server`]: crate::mcp_server::server::start_mcp_server
pub(crate) fn render_panic_payload(payload: &(dyn Any + Send)) -> String {
    const MAX_CHARS: usize = 200;
    let raw = payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| payload.downcast_ref::<&str>().copied())
        .unwrap_or("<non-string panic payload>");
    // `char_indices().nth(MAX_CHARS)` stops on the (MAX_CHARS + 1)-th char, so
    // the walk is bounded by the constant instead of by the payload length —
    // the whole point of PC-2. The index it yields is a char boundary, so the
    // slice below is always valid UTF-8.
    match raw.char_indices().nth(MAX_CHARS) {
        Some((cut, _)) => format!("{}…", &raw[..cut]),
        None => raw.to_string(),
    }
}

/// Implement ServerHandler for McpHandler.
///
/// Uses the combined `self.tool_router` field (all 9 category routers)
/// for tool dispatch, listing, and lookup.
impl ServerHandler for McpHandler {
    /// Dispatch a tool call, containing a panicking tool body (#1611, F2).
    ///
    /// Why the HTTP layer is not enough: rmcp's
    /// `StreamableHttpService::spawn_session_worker` runs this handler inside
    /// `tokio::spawn`, and rmcp 1.8.0 has no `catch_unwind` anywhere in its
    /// source. A panic raised in a tool therefore never unwinds the HTTP
    /// request future — it unwinds the session worker task, which drops
    /// `svc.waiting()`, closes the session, and leaves the client holding a
    /// dead transport with no error. `CatchPanicLayer` on the router (see
    /// `super::server::build_mcp_router`) can only see panics raised on the
    /// HTTP request path, so it cannot rescue this one.
    ///
    /// Catching it here keeps the session worker alive for the next call and
    /// works on every transport (stdio included), because containment happens
    /// at the dispatch boundary rather than at the HTTP boundary. The answer is
    /// the SHARED envelope (#S14): JSON-RPC `-32603` with
    /// `panic_containment::PANIC_CONTAINED_MESSAGE`, identical to what the HTTP
    /// middleware returns for a panic it catches.
    ///
    /// `AssertUnwindSafe` is the honest annotation: the guarded future borrows
    /// `&self` across awaits, which the compiler cannot prove unwind-safe,
    /// and the invariant we rely on is exactly the one this function
    /// establishes — a caught panic is logged and reported, never resumed.
    ///
    /// Known limit, accepted on purpose: containment restores the TRANSPORT, not
    /// the side effects. A tool that panicked after having already written an
    /// export, spawned a crawl, or charged a rate-limit token is reported as a
    /// clean failure, so a client that retries duplicates that work. Rolling the
    /// effect back is a per-tool idempotency concern (the CLI export path owns
    /// it), not something a boundary `catch_unwind` can provide — and a tool
    /// that panics is the one case where the caller is told exactly what
    /// happened, because the panic hook logged it.
    async fn call_tool(
        &self,
        request: rmcp::model::CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let tool_name = request.name.clone();
        // T15 (#3196): the request's own cancellation token. rmcp fires it when
        // the client sends `notifications/cancelled`; until this slice nothing
        // read it, so a dropped call kept crawling.
        let call_cancel = context.ct.clone();
        // Bind this call to the MCP session it arrived on, once per handler.
        // The transport put the HTTP request's parts in the extensions, which is
        // the only place the `Mcp-Session-Id` header is visible from a tool. A
        // call with no session id leaves the scope unbound: `McpHandler::http_client`
        // then returns the container's shared facade (the documented fallback).
        self.session_cookies
            .bind(&context.extensions, &self.state.container)
            .await;
        let tcc = rmcp::handler::server::tool::ToolCallContext::new(self, request, context);
        // The dispatch runs INSIDE the call's cancellation scope: a tool that
        // starts a run reads the token there and stops before its next fetch
        // (cooperative, never an abort — #3145 S7).
        //
        // #3296 (T10 E14): a tool whose BODY needs a cargo feature this build
        // was compiled without answers from HERE, before the body is entered —
        // and inside the same supervision as any other dispatch, so the
        // cancellation/deadline/panic envelope is identical. Why the dispatch
        // choke point and not the handler: the answer is a fact about the
        // binary, the same for every gated tool, and asking before the body
        // means a call that cannot succeed never spends an SSRF check, a rate
        // limit token or a network round trip. `feature_gate` owns the rows;
        // this match keeps zero knowledge of which tools they are. The gate is
        // also asked before argument deserialization (rmcp parses inside
        // `tool_router.call`): no argument can make an uncompiled feature work,
        // so that is the answer the caller needs first.
        let dispatch = AssertUnwindSafe(async {
            if let Some(gate) = feature_gate::blocking_gate(&tool_name) {
                return Ok(gate.error_result().into());
            }
            self.tool_router.call(tcc).await
        })
        .catch_unwind();
        // #3253: the budget belongs to the tool that is about to run, not to the
        // server that hosts it. An undeclared tool answers `None` here, which is
        // the pre-#3203 behaviour; `tests/mcp_tool_budget_registry_test.rs` is
        // what keeps that from being a silent gap.
        let deadline = self.tool_deadlines.deadline_for(&tool_name);
        match handlers::call_cancel::scope_dispatch(call_cancel, &tool_name, deadline, dispatch)
            .await
        {
            Supervised::Answered(Ok(result)) => result,
            // #3203 S3: the deadline has its own answer, so "we ran out of
            // time" is never reported as a tool failure and never as a client
            // cancellation (`notifications/cancelled` answers whatever the
            // tool itself produced).
            Supervised::DeadlineExceeded { deadline } => Err(
                handlers::call_cancel::deadline_exceeded_error(&tool_name, deadline),
            ),
            Supervised::Answered(Err(payload)) => {
                tracing::error!(
                    tool = %tool_name,
                    panic.payload = %render_panic_payload(payload.as_ref()),
                    "MCP tool panicked — contained as a tool error; session worker survives"
                );
                Err(McpError::internal_error(
                    panic_containment::PANIC_CONTAINED_MESSAGE,
                    None,
                ))
            },
        }
    }

    async fn list_tools(
        &self,
        _request: Option<rmcp::model::PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        Ok(ListToolsResult {
            tools: self.tool_router.list_all(),
            ..ListToolsResult::default()
        })
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        self.tool_router.get(name).cloned()
    }

    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(rmcp::model::Implementation::from_build_env())
    }
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
