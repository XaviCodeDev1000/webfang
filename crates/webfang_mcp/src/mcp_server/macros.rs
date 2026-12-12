//! Shared macros for MCP handlers

/// Acquire a per-category semaphore permit with error mapping.
///
/// Usage: `let _permit = acquire_semaphore!(self, category_name);`
/// Where category_name is one of: ai, scraping, export, obsidian, content, url_utils, security, assets
///
/// The wait is bounded by the current tool call's cancellation token
/// (#3294): when the call's deadline expires (or the client cancels), a
/// caller queued behind saturated permits aborts its acquire instead of
/// waiting past the deadline. See
/// [`call_cancel::acquire_permit`](crate::mcp_server::handlers::call_cancel::acquire_permit).
/// Outside a dispatch the acquire is unbounded, exactly as before.
#[macro_export]
macro_rules! acquire_semaphore {
    ($self:expr, $category:ident) => {
        $crate::mcp_server::handlers::call_cancel::acquire_permit(&$self.state.semaphores.$category)
            .await?
    };
}
