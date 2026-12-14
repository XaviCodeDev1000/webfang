//! Per-call cancellation and deadline for the tool dispatch (T15, #3196;
//! T15b, #3203).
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
//! # The deadline (#3203) — the same token, a second authority
//!
//! `ServerOptions::request_timeout_secs` is mounted on the HTTP router as a
//! `tower_http::TimeoutLayer`, and `server::build_mcp_router` records the limit
//! in its own comment: that layer bounds the REQUEST future, so once rmcp has
//! answered with an SSE stream the tool keeps running past it. The deadline
//! therefore lives here, at the dispatch choke point, and it is enforced the
//! SAME cooperative way a client cancellation is: when the timer expires this
//! module fires the call's own token, the item in flight drains, the crawl starts
//! nothing after it, and the caller is answered the structured error
//! `deadline_exceeded_error` builds. The dispatch future is never dropped, so
//! a deadline is not an abort (T7A S7 again) and `tokio::time::timeout` around
//! the tool call is still the wrong answer.
//!
//! WHICH deadline is not this module's question (#3253): `call_tool` resolves it
//! from the TOOL's own declaration (`handlers::tool_budget`), capped or disabled
//! by `WEBFANG_MCP_TOOL_DEADLINE_SECS`. This module receives the resulting
//! `Option<Duration>` and knows nothing else — a crawl arrives here unbounded by
//! default, a URL parse arrives with its declared budget.
//!
//! Which authority fired is not inferable from the token alone — a deadline
//! cancels the token too — so `scope_dispatch` reports the deadline's own
//! event and suppresses the client-cancelled one. That is what keeps "we ran
//! out of time" distinguishable from "the client gave up" for an operator, the
//! same distinction S3 of #3203 requires on the wire.
//!
//! # Scope
//!
//! The scope covers the dispatch future only, which is polled inline by
//! `call_tool` in the session worker's task. Workers a tool spawns do NOT
//! inherit it, by design: a tool must CLONE the token into the run it starts
//! (the crawl tools hand it to `EngineOptions::cancel_token`), so the
//! observation points are explicit rather than ambient magic.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use rmcp::ErrorData as McpError;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio_util::sync::CancellationToken;

tokio::task_local! {
    /// Cancellation token of the tool call being dispatched right now.
    static CALL_CANCEL: CancellationToken;
}

/// `data.reason` slug of a call that ran out of time (#3203, S3).
///
/// Distinct from the `validation::REASON_*` slugs (those describe an argument
/// the caller got wrong) and from `client_cancelled` (that is not a failure and
/// never reaches the wire as an error produced by this module).
pub(crate) const DEADLINE_EXCEEDED: &str = "deadline_exceeded";

/// Where the deadline came from, named in the event so an operator knows which
/// knob to raise (#3253).
///
/// Not `request_timeout_secs` any more: that field bounds the request future
/// only. The budget a call was dispatched under is the tool's own declaration in
/// `handlers::tool_budget`, optionally capped or disabled by
/// `WEBFANG_MCP_TOOL_DEADLINE_SECS`.
const DEADLINE_AUTHORITY: &str = "tool_budget";

/// How one supervised dispatch ended.
///
/// A separate type rather than an `Option`: "the deadline fired" and "the tool
/// answered something empty" must not be confusable at the call site.
#[derive(Debug)]
pub(crate) enum Supervised<T> {
    /// The dispatch finished on its own; `T` is whatever it produced (a tool
    /// answer, a tool error, or a contained panic payload).
    Answered(T),
    /// The deadline expired first. The dispatch still drained — that is the
    /// cooperative half — and its output is deliberately dropped: a result the
    /// caller waited too long for must not be presented as a success.
    DeadlineExceeded {
        /// The deadline that was exceeded, for the answer and the event.
        deadline: Duration,
    },
}

/// Run `dispatch` with `token` installed as the current call's token, under
/// `deadline`, and log ONE structured event for the authority that ended it.
///
/// `deadline: None` disables the deadline (a handler the transport did not
/// configure one for, e.g. stdio today) and leaves the previous behaviour
/// exactly as #3196 shipped it.
///
/// The event fires after the dispatch returns, which is what makes it
/// deterministic on every transport: the alternative (a side task racing the
/// dispatch) can miss the notification when a call drains faster than the task
/// is polled, and a lost "the client gave up" is exactly the diagnosis gap S2
/// of #3196 exists to close. It names the tool and the authority, and it is a
/// `tracing` event on the JSONL trace (`FileTraceLayer`,
/// `docs/src/debugging.md`), not a `warn!` nobody can query.
pub(crate) async fn scope_dispatch<F, T>(
    token: CancellationToken,
    tool_name: &str,
    deadline: Option<Duration>,
    dispatch: F,
) -> Supervised<T>
where
    F: Future<Output = T>,
{
    let observed = token.clone();
    let outcome = CALL_CANCEL
        .scope(token.clone(), with_deadline(token, deadline, dispatch))
        .await;

    match outcome {
        Supervised::Answered(_) => {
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
        },
        Supervised::DeadlineExceeded { deadline } => {
            tracing::warn!(
                tool = %tool_name,
                cancellation = DEADLINE_EXCEEDED,
                authority = DEADLINE_AUTHORITY,
                deadline_ms = deadline_millis(deadline),
                drained = true,
                "MCP tool call exceeded its deadline — the call token was cancelled \
                 cooperatively, the step in flight drained, and the caller was answered \
                 a structured deadline error"
            );
        },
    }
    outcome
}

/// Race `dispatch` against `deadline`, cancelling the call's token when it
/// expires and still draining the future that was in flight.
///
/// `biased` matters: a dispatch that finished at the same instant the timer
/// expired is reported as an ANSWER, never as a timeout. Dropping the future on
/// the deadline branch would be the abort T7A S7 rejects, so the future is
/// awaited to completion and only its output is discarded.
async fn with_deadline<F, T>(
    token: CancellationToken,
    deadline: Option<Duration>,
    dispatch: F,
) -> Supervised<T>
where
    F: Future<Output = T>,
{
    let Some(deadline) = deadline else {
        return Supervised::Answered(dispatch.await);
    };

    let mut dispatch = std::pin::pin!(dispatch);
    let timer = tokio::time::sleep(deadline);
    tokio::pin!(timer);

    // The borrow of `dispatch` ends with this block, which is what lets the
    // drain below await the same future again.
    let answered = tokio::select! {
        biased;
        output = dispatch.as_mut() => Some(output),
        () = &mut timer => None,
    };

    match answered {
        Some(output) => Supervised::Answered(output),
        None => {
            // Whoever cancelled FIRST owns the answer. A client cancellation is
            // not instantaneous from this future's point of view: the dispatch
            // keeps draining after the token fires, so a client that gave up
            // before the budget expired is still draining when the timer does.
            // The already-cancelled token is that earlier authority, and it
            // wins — answering the deadline here would report "we ran out of
            // time" for a call the client gave up on (S3 of #3203 requires the
            // two to stay distinguishable).
            if token.is_cancelled() {
                return Supervised::Answered(dispatch.as_mut().await);
            }
            // The token is the call's own: the same cancellation path
            // `notifications/cancelled` uses, fired by the server instead.
            token.cancel();
            let _drained = dispatch.as_mut().await;
            Supervised::DeadlineExceeded { deadline }
        },
    }
}

/// The structured answer an exceeded deadline produces (#3203, S3).
///
/// Channel A with `-32603`, the code this server already uses for every
/// server-side fault (see `docs/src/mcp-error-contract.md`), so a consumer can
/// tell it apart from a tool failure (Channel B: `isError`, no `error` member)
/// by shape alone — and from a client cancellation, which answers whatever the
/// tool itself produced rather than an error raised here.
///
/// `data` is the machine-readable half, so no caller has to parse the message:
/// `reason` is [`DEADLINE_EXCEEDED`], `tool` names the call that ran out of
/// time, and `deadline_ms` names the budget it exceeded.
pub(crate) fn deadline_exceeded_error(tool_name: &str, deadline: Duration) -> McpError {
    McpError::internal_error(
        format!(
            "tool call '{tool_name}' exceeded its {} deadline",
            describe(deadline)
        ),
        Some(serde_json::json!({
            "reason": DEADLINE_EXCEEDED,
            "tool": tool_name,
            "deadline_ms": deadline_millis(deadline),
        })),
    )
}

/// `deadline` in whole milliseconds, saturating instead of wrapping.
fn deadline_millis(deadline: Duration) -> u64 {
    u64::try_from(deadline.as_millis()).unwrap_or(u64::MAX)
}

/// The deadline as an operator or a caller reads it: `1000 ms` below a second,
/// `2 s` above it.
fn describe(deadline: Duration) -> String {
    if deadline.subsec_millis() == 0 && deadline.as_secs() > 0 {
        format!("{} s", deadline.as_secs())
    } else {
        format!("{} ms", deadline_millis(deadline))
    }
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

/// `data.reason` slug when a semaphore wait ends because the call ended
/// (#3294): the deadline fired the call token, or the client cancelled. The
/// deadline case never reaches a caller verbatim — `scope_dispatch` answers
/// `deadline_exceeded_error` for it — so this slug only surfaces on the
/// client-cancelled and direct-call paths.
pub(crate) const CALL_CANCELLED: &str = "call_cancelled";

/// Acquire one permit from a category semaphore, bounded by the current
/// call's cancellation token (#3294).
///
/// The deadline this module enforces is cooperative: when it expires,
/// `with_deadline` cancels the call token and drains the dispatch. A plain
/// `Semaphore::acquire_owned().await` never observes that token, so a call
/// queued behind saturated permits (the 9th caller against the scraping
/// category's 8) waited forever — past its deadline, past a client
/// cancellation, with no structured error ever answered.
///
/// Racing the acquire against the ambient token closes that: on deadline
/// expiry the wait aborts, the handler propagates this error, the drain
/// completes, and `scope_dispatch` answers the structured deadline error.
/// Ordinary contention is untouched — the token fires only when the call
/// itself is over, so a queued caller whose permit frees first still waits
/// and proceeds. Outside a dispatch (no token installed) this is exactly
/// the previous unbounded acquire.
pub(crate) async fn acquire_permit(
    semaphore: &Arc<Semaphore>,
) -> Result<OwnedSemaphorePermit, McpError> {
    let arc = semaphore.clone();
    let closed = |e: tokio::sync::AcquireError| {
        McpError::internal_error(format!("semaphore error: {e}"), None)
    };
    match current_call_cancel_token() {
        // `biased`: a permit that is available NOW wins over a token that
        // fired at the same instant — the work can proceed without error.
        Some(token) => tokio::select! {
            biased;
            permit = arc.acquire_owned() => permit.map_err(closed),
            () = token.cancelled() => Err(McpError::internal_error(
                "semaphore acquire cancelled: the tool call was cancelled or \
                 exceeded its deadline",
                Some(serde_json::json!({ "reason": CALL_CANCELLED })),
            )),
        },
        None => arc.acquire_owned().await.map_err(closed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Outer bound for every wait below: a regression hangs the acquire, and
    /// the test must FAIL on that hang (timeout), never pass by it.
    const ACQUIRE_BOUND: Duration = Duration::from_secs(5);

    /// A semaphore with every permit held by the test itself: the scraping
    /// category's shape (#3294) — 8 permits, all taken, so the next caller
    /// can only wait.
    async fn saturated_async(permits: usize) -> (Arc<Semaphore>, Vec<OwnedSemaphorePermit>) {
        let semaphore = Arc::new(Semaphore::new(permits));
        let mut held = Vec::with_capacity(permits);
        for _ in 0..permits {
            held.push(
                semaphore
                    .clone()
                    .acquire_owned()
                    .await
                    .expect("permits are free while the test arranges saturation"),
            );
        }
        (semaphore, held)
    }

    /// #3294: a caller queued behind saturated permits must NOT wait past
    /// its call's end. The token is already cancelled (deadline fired or
    /// client gone) and no permit will ever free inside the bound, so the
    /// only acceptable outcomes are a prompt error — a hang is the defect.
    #[tokio::test]
    async fn acquire_aborts_when_call_token_already_cancelled() {
        let (semaphore, _held) = saturated_async(8).await;
        let token = CancellationToken::new();
        token.cancel();

        let outcome = tokio::time::timeout(
            ACQUIRE_BOUND,
            CALL_CANCEL.scope(token, acquire_permit(&semaphore)),
        )
        .await
        .expect("acquire must answer after cancellation, not hang past the call");

        let error = outcome.expect_err("a cancelled call must not acquire a permit");
        assert_eq!(
            error
                .data
                .as_ref()
                .and_then(|data| data.get("reason"))
                .and_then(serde_json::Value::as_str),
            Some(CALL_CANCELLED),
            "the cancelled wait names its cause machine-readably: {error:?}"
        );
    }

    /// #3294 acceptance, distinguishing waiting from being stuck: under a
    /// live deadline, ordinary contention stays a wait. The permit frees
    /// shortly after the acquire starts; the caller must still be waiting
    /// when it frees (elapsed ≈ the hold) and then proceed — not error.
    #[tokio::test]
    async fn acquire_waits_under_a_live_deadline_until_a_permit_frees() {
        let semaphore = Arc::new(Semaphore::new(1));
        let held = semaphore
            .clone()
            .acquire_owned()
            .await
            .expect("the single permit starts free");
        let releaser = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(200)).await;
            drop(held);
        });

        let started = std::time::Instant::now();
        let outcome = tokio::time::timeout(
            ACQUIRE_BOUND,
            CALL_CANCEL.scope(CancellationToken::new(), acquire_permit(&semaphore)),
        )
        .await
        .expect("contention under a live deadline must wait, not hang");
        releaser.await.expect("releaser task must not panic");

        assert!(
            outcome.is_ok(),
            "a permit freed under a live deadline must be granted: {outcome:?}"
        );
        assert!(
            started.elapsed() >= Duration::from_millis(150),
            "the caller must have WAITING behind the held permit, not \
             acquired instantly: elapsed {:?}",
            started.elapsed()
        );
    }

    /// #3294 end to end at the dispatch choke point: a deadline fires while
    /// the dispatch is queued on the semaphore. The token cancellation must
    /// abort the wait so `scope_dispatch` can drain and report
    /// `DeadlineExceeded` (which `call_tool` answers as the structured
    /// deadline error) instead of draining forever.
    #[tokio::test]
    async fn deadline_expires_a_dispatch_blocked_on_a_saturated_semaphore() {
        let (semaphore, _held) = saturated_async(8).await;

        let outcome = tokio::time::timeout(
            ACQUIRE_BOUND,
            scope_dispatch(
                CancellationToken::new(),
                "scrape_url",
                Some(Duration::from_millis(200)),
                acquire_permit(&semaphore),
            ),
        )
        .await
        .expect("the deadline must end a semaphore-blocked dispatch, not hang");

        assert!(
            matches!(outcome, Supervised::DeadlineExceeded { .. }),
            "expiry while queued must report the deadline, got: {outcome:?}"
        );
    }

    /// PRESERVE: outside a dispatch (direct handler calls, unit tests) there
    /// is no token, and a free permit is still granted immediately — the
    /// pre-#3294 behaviour.
    #[tokio::test]
    async fn acquire_without_a_dispatch_grants_a_free_permit() {
        let semaphore = Arc::new(Semaphore::new(1));
        let permit = tokio::time::timeout(ACQUIRE_BOUND, acquire_permit(&semaphore))
            .await
            .expect("a free permit must not wait");
        assert!(
            permit.is_ok(),
            "outside a dispatch the acquire is the previous plain acquire"
        );
    }
}
