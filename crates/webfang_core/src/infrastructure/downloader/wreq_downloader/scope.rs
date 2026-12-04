//! Cookie-jar lifetime for the wreq stack (#3161).
//!
//! `Shared` and `Session` leave the client-level jar in charge — the historical
//! behavior, and what every non-CLI caller keeps — while `Operation` installs a
//! fresh jar for each `Downloader::fetch` call, including that call's retries and
//! redirect hops. Split out of `wreq_downloader.rs` by seam (and to keep that
//! grandfathered file from growing), following the `dns_budget.rs` precedent.
//!
//! The rule for a fresh operation jar is not restated here: it is
//! `application::http_client::operation_jar`, the SAME function the MCP facade
//! uses, so the two consumers of "one operation, one jar" cannot drift apart.

use std::sync::Arc;

use url::Url;
use wreq::cookie::Jar;

use super::WreqDownloader;

impl WreqDownloader {
    /// How long a cookie jar lives for this stack (#3161).
    ///
    /// A builder rather than a twelfth positional parameter on `new`, for the
    /// reason the `--ignore-waf` knob is one: the scope is optional behaviour,
    /// most call sites never set it, and a name states it better than an
    /// argument does. No scope changes any request: only `Operation` installs a
    /// per-request jar, and the other two keep the client-level jar this
    /// downloader was built with — which is why an MCP or benchmark caller that
    /// leaves the default alone is byte-identical to the pre-#3161 stack.
    #[must_use]
    pub fn with_cookie_jar_scope(mut self, scope: crate::domain::JarScope) -> Self {
        self.cookie_jar_scope = scope;
        self
    }

    /// The jar one OPERATION starts from, or `None` when the client-level jar
    /// is what this scope wants.
    ///
    /// One jar per fetch call, not per attempt: the retry ladder and the
    /// redirect hops of a single fetch are one operation, so they share the jar
    /// — the same unit of work the MCP facade calls an operation.
    pub(super) fn operation_jar(&self, url: &Url) -> Option<Arc<Jar>> {
        matches!(self.cookie_jar_scope, crate::domain::JarScope::Operation).then(|| {
            crate::application::http_client::operation_jar(self.seed_jar.as_deref(), url.as_str())
        })
    }
}
