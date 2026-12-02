//! Per-call cancellation for the tool dispatch (T15, #3196).
//!
//! # Where the token comes from
//!
//! rmcp hands every dispatched call a `RequestContext` whose `ct` field is
//! cancelled when the client sends `notifications/cancelled`
//! (`rmcp::service::serve_server` → `local_ct_pool` → `ct.cancel()`). That
//! token is the ONLY cancellation signal a tool call has, and until #3196
//! `McpHandler::call_tool` ignored it.
//!
//! # Why a task-local and not an abort
//!
//! The tool body (`crawl_site`, ...) is reached through
//! [`ToolRouter::call`](rmcp::handler::server::tool::ToolRouter::call), which
//! builds the tool's future from the params the wire carried — it takes no
//! `RequestContext`, so the token cannot travel as an argument without
//! changing every signature. It travels as an AMBIENT value instead: the
//! dispatch future runs inside `CALL_CANCEL`'s scope, and a handler that
//! reaches a fetch path reads it with `current_call_cancel_token`.
//!
//! Aborting the whole dispatch (`tokio::time::timeout` around it, dropping the
//! future) was explicitly rejected: T7A (#3145, S7) records that the naive
//! abort loses the drain of the item in flight. Cooperative cancellation
//! instead stops the NEXT unit of work and lets the current one finish.
//!
//! # Scope
//!
//! The scope covers the dispatch future only, which is polled inline by
//! `call_tool` in the session worker's task. Workers a tool spawns do NOT
//! inherit it, by design: a tool must CLONE the token into the run it starts
//! (the crawl tools hand it to `EngineOptions::cancel_token`), so the
//! observation points are explicit rather than ambient magic.

use std::future::Future;

use tokio_util::sync::CancellationToken;

tokio::task_local! {
    /// Cancellation token of the tool call being dispatched right now.
    static CALL_CANCEL: CancellationToken;
}

/// Run `dispatch` with `token` installed as the current call's token, and log
/// ONE structured event when the caller cancelled (S2, #3196).
///
/// The event fires after the dispatch returns, which is what makes it
/// deterministic on every transport: the alternative (a side task racing the
/// dispatch) can miss the notification when a call drains faster than the task
/// is polled, and a lost "the client gave up" is exactly the diagnosis gap S2
/// exists to close. It names the tool and the cancellation so an operator can
/// tell "the client gave up" from "the server failed", and it is a `tracing`
/// event on the JSONL trace (`FileTraceLayer`, `docs/src/debugging.md`), not a
/// `warn!` nobody can query.
pub(crate) async fn scope_dispatch<F, T>(
    token: CancellationToken,
    tool_name: &str,
    dispatch: F,
) -> T
where
    F: Future<Output = T>,
{
    let observed = token.clone();
    let output = CALL_CANCEL.scope(token, dispatch).await;
    if observed.is_cancelled() {
        tracing::info!(
            tool = %tool_name,
            cancellation = "client_cancelled",
            authority = "notifications/cancelled",
            drained = true,
            "MCP tool call cancelled by the client — no new work starts after the \
             step in flight, which drained before this call answered"
        );
    }
    output
}

/// The cancellation token of the tool call currently being dispatched.
///
/// `None` outside a dispatch (unit tests, a handler called directly). A tool
/// that starts a long run must clone it into that run:
/// `EngineOptions::cancel_token`, the entry-guard dial, a batch fan-out.
#[must_use]
pub(crate) fn current_call_cancel_token() -> Option<CancellationToken> {
    CALL_CANCEL.try_with(|token| token.clone()).ok()
}
