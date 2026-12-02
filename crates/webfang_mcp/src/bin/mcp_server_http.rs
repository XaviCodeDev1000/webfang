// unwrap/expect are denied workspace-wide and inherited by this bin from the
// package's `[lints] workspace = true` (#2354); this attribute is the
// test-only carve-out for this bin's cfg(test) mods.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]
//! MCP Server — Streamable HTTP transport (binary entry point).
//!
//! Launches the webfang MCP server over HTTP on `127.0.0.1:8080/mcp` by
//! default, with full clap-based configuration (`--help` for all flags).
//! This replaces the old `examples/mcp_server.rs` example.

use std::net::SocketAddr;
use std::num::{NonZeroU64, NonZeroUsize};
use std::sync::Arc;

use anyhow::Result;
use clap::parser::ValueSource;
use clap::{CommandFactory, FromArgMatches, Parser};
use webfang_core::domain::ssrf_guard::WEBFANG_MCP_DISABLE_SSRF_ENV;
use webfang_mcp::mcp_server::server::{
    plaintext_bind_warning, require_auth_or_explicit_anonymous, resolve_auth_token,
    start_mcp_server, AuthTokenSource, ServerOptions, AUTH_TOKEN_FILE_ENV, DEFAULT_MAX_SESSIONS,
    DEFAULT_MCP_ADDR, DEFAULT_SESSION_CAP_WINDOW_SECS, MAX_ALLOWED_SESSIONS_CAP,
    REDACTED_CREDENTIAL,
};
use webfang_mcp::mcp_server::{build_container, build_mcp_state, default_dom_inspector, McpState};
/// Webfang MCP Server — Streamable HTTP transport.
///
/// # Redacted `Debug` (#1615, F9)
///
/// `--auth-token` / `WEBFANG_MCP_AUTH_TOKEN` arrives as a raw `String` and
/// clap hands the parsed struct to whoever asks for it, `Debug` included. The
/// `Debug` impl is therefore hand-written: a derived one renders the bearer
/// token in full, and this is a `main` that already warns, logs, and prints
/// startup diagnostics. See [`ServerOptions`] for the same treatment on the
/// library type.
///
/// `--auth-token-file` / `WEBFANG_MCP_AUTH_TOKEN_FILE` (#3195) adds a second
/// field with the same treatment: the PATH of a secret mount is itself a fact
/// no log line needs, so it renders as the presence marker too.
#[derive(Parser)]
#[command(
    name = "webfang-mcp",
    version,
    about = "Webfang MCP Server (HTTP transport)",
    long_about = "Exposes the scraper tool registry via the Model Context Protocol over Streamable HTTP."
)]
struct Args {
    /// Bind address (host:port) for the MCP server.
    #[arg(long, env = "WEBFANG_MCP_BIND", default_value = DEFAULT_MCP_ADDR)]
    bind: SocketAddr,

    /// Request timeout in seconds.
    #[arg(long, env = "WEBFANG_MCP_TIMEOUT_SECS", default_value_t = 30)]
    timeout_secs: u64,

    /// Max request body size in bytes.
    #[arg(long, env = "WEBFANG_MCP_BODY_LIMIT", default_value_t = 10_485_760)]
    body_limit: usize,

    /// Rate limit: requests per second.
    #[arg(long, env = "WEBFANG_MCP_RATE", default_value_t = 10)]
    rate: u32,

    /// Rate limit: burst size.
    #[arg(long, env = "WEBFANG_MCP_BURST", default_value_t = 20)]
    burst: u32,

    /// Admission cap: how many new MCP sessions may be created per window
    /// before the server sheds further ones with 429 (#1611, F6). Must be
    /// > 0 and <= MAX_ALLOWED_SESSIONS_CAP.
    #[arg(
        long,
        env = "WEBFANG_MCP_MAX_SESSIONS",
        default_value_t = DEFAULT_MAX_SESSIONS
    )]
    max_sessions: usize,

    /// Admission cap: how long (seconds) one admitted session keeps its slot in
    /// the budget. Must be > 0. Defaults to rmcp's own session keep-alive.
    /// Shorter values are accepted with a warning: the cap then bounds the
    /// CREATION RATE, not the number of live sessions.
    #[arg(
        long,
        env = "WEBFANG_MCP_SESSION_CAP_WINDOW_SECS",
        default_value_t = DEFAULT_SESSION_CAP_WINDOW_SECS
    )]
    session_cap_window_secs: u64,

    /// Auth token; if set, requires `Authorization: Bearer <token>`.
    ///
    /// PRECEDENCE for the startup token: `--auth-token`, then
    /// `WEBFANG_MCP_AUTH_TOKEN`, then `--auth-token-file` (or
    /// `WEBFANG_MCP_AUTH_TOKEN_FILE`). The first surface that supplies a token
    /// wins; when two of them supply DIFFERENT tokens the server refuses to
    /// start and the error names the winning surface.
    #[arg(long, env = "WEBFANG_MCP_AUTH_TOKEN")]
    auth_token: Option<String>,

    /// Read the auth token from a file instead of argv or the environment.
    ///
    /// Read exactly ONCE at startup, with surrounding whitespace trimmed (a
    /// mount usually appends a newline). It is the LOWEST-precedence surface,
    /// and a configured file is always read: a missing, unreadable or EMPTY
    /// file refuses to start with the same fail-closed message a missing token
    /// produces, so the server never comes up anonymously because a mount was
    /// not ready. Neither the path nor the token is ever printed.
    #[arg(long, env = AUTH_TOKEN_FILE_ENV)]
    auth_token_file: Option<std::path::PathBuf>,

    /// Serve requests with NO token configured (#1611, G-18) — the development
    /// mode. Off by default: an unset credential used to mean "anyone who can
    /// reach the socket", which is a fail-open default for a security boundary.
    /// Only honoured on a loopback bind; a routable bind without a token is
    /// still refused.
    #[arg(long, env = "WEBFANG_MCP_ALLOW_ANONYMOUS")]
    allow_anonymous: bool,

    /// Allowed root directories for absolute `output_dir` and `checkpoint_dir`
    /// paths (#696, #1588). Repeatable or comma-separated. When omitted,
    /// absolute `output_dir`/`checkpoint_dir` values are rejected
    /// (fail-closed); relative paths always work.
    #[arg(long, env = "WEBFANG_MCP_EXPORT_ROOTS", value_delimiter = ',')]
    export_roots: Vec<std::path::PathBuf>,
}

/// Redacted `Debug` for [`Args`] (#1615, F9).
///
/// The token renders as `Some("[REDACTED]")` — presence, never value. Every
/// other field is a non-secret knob and stays visible, because a redacted
/// `Debug` that hides the bind address is worse than none: it is exactly the
/// field an operator checks when the server refuses to start.
impl std::fmt::Debug for Args {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Args")
            .field("bind", &self.bind)
            .field("timeout_secs", &self.timeout_secs)
            .field("body_limit", &self.body_limit)
            .field("rate", &self.rate)
            .field("burst", &self.burst)
            .field("max_sessions", &self.max_sessions)
            .field("session_cap_window_secs", &self.session_cap_window_secs)
            .field(
                "auth_token",
                &self.auth_token.as_ref().map(|_| REDACTED_CREDENTIAL),
            )
            .field(
                "auth_token_file",
                &self.auth_token_file.as_ref().map(|_| REDACTED_CREDENTIAL),
            )
            .field("allow_anonymous", &self.allow_anonymous)
            .field("export_roots", &self.export_roots)
            .finish()
    }
}

/// Compose the [`McpState`] this binary ships (#1294 NS-01).
///
/// Thin transport-local wrapper over the shared [`build_mcp_state`] root (#1300);
/// see the stdio binary's copy for why the wrapper stays per-binary.
///
/// # Errors
/// Propagates [`build_mcp_state`] failures (`ScraperError::Config`).
fn build_state(
    container: Arc<webfang_core::application::container::Container>,
    export_roots: Vec<std::path::PathBuf>,
) -> webfang_core::error::Result<McpState> {
    Ok(build_mcp_state(container, export_roots)?.with_inspector(default_dom_inspector()))
}

/// Validate the session admission cap (#1611, F6) at the argv boundary.
///
/// `ServerOptions` types both knobs as `NonZero*`, so a zero coming from a flag
/// or `WEBFANG_MCP_MAX_SESSIONS` is a misconfiguration and NOT a mode: clamping
/// it to 1 in silence is how `CategoryLimits` used to hide one, and reading it
/// as "never release" would turn the cap into a lifetime lockout. Both fail
/// fast with a Spanish operator message instead.
///
/// The upper bound is the same discipline applied to MAGNITUDE rather than to
/// zero: `SessionCap` pre-reserves its deque to the accepted maximum, so an
/// absurd value is not a big number, it is a multi-gigabyte reservation that
/// aborts the process with a raw allocator message before this function can
/// say anything. See [`MAX_ALLOWED_SESSIONS_CAP`] for the ceiling and its
/// justification.
fn require_positive_max_sessions(raw: usize) -> Result<NonZeroUsize> {
    if raw > MAX_ALLOWED_SESSIONS_CAP {
        return Err(anyhow::anyhow!(
            "El límite de sesiones no puede superar {MAX_ALLOWED_SESSIONS_CAP} (recibido: {raw}). Defina --max-sessions o WEBFANG_MCP_MAX_SESSIONS con un valor dentro del rango."
        ));
    }
    NonZeroUsize::new(raw).ok_or_else(|| {
        anyhow::anyhow!(
            "El límite de sesiones debe ser mayor que 0 (recibido: {raw}). Defina --max-sessions o WEBFANG_MCP_MAX_SESSIONS con un valor positivo."
        )
    })
}

/// Spanish warning for a window shorter than rmcp's session keep-alive: a slot
/// is released one window after its admission, so a window shorter than the
/// session's maximum life no longer bounds the number of LIVE sessions — it
/// bounds the creation rate instead, while the session map keeps growing until
/// rmcp reaps it. Accepted with a warning rather than refused, because a short
/// window is a legitimate (if different) policy, and silently accepting it
/// leaves the operator believing a cap is on when it is not bounding anything
/// that matters.
const SHORT_WINDOW_WARNING: &str =
    "La ventana del límite de sesiones es más corta que el keep-alive de sesión de rmcp: el límite ya no acota las sesiones vivas, solo la tasa de creación. Aumente --session-cap-window-secs o WEBFANG_MCP_SESSION_CAP_WINDOW_SECS.";

/// Window counterpart of [`require_positive_max_sessions`]: zero would mean
/// "a slot is never released", silently converting the cap into a permanent one
/// for the life of the process. A window that is merely SHORT is accepted, with
/// the operator told what it changes (see [`SHORT_WINDOW_WARNING`]).
fn require_positive_session_cap_window(raw: u64) -> Result<NonZeroU64> {
    let window = NonZeroU64::new(raw).ok_or_else(|| {
        anyhow::anyhow!(
            "La ventana del límite de sesiones debe ser mayor que 0 segundos (recibido: {raw}). Defina --session-cap-window-secs o WEBFANG_MCP_SESSION_CAP_WINDOW_SECS con un valor positivo."
        )
    })?;

    if raw < DEFAULT_SESSION_CAP_WINDOW_SECS {
        tracing::warn!(
            session_cap_window_secs = raw,
            keep_alive_secs = DEFAULT_SESSION_CAP_WINDOW_SECS,
            user_message = SHORT_WINDOW_WARNING,
            "session admission cap window is shorter than the session keep-alive — \
             the cap bounds the creation rate, not the number of live sessions"
        );
    }

    Ok(window)
}

/// Spanish warning printed when the operator explicitly asks for anonymous
/// operation (#1611, G-18): the mode is legitimate, but it should never be
/// mistaken for a hardened deployment.
const ANONYMOUS_START_WARNING: &str =
    "El servidor MCP acepta peticiones sin token en loopback. Cualquier proceso local puede usar todas las herramientas. Defina --auth-token (o WEBFANG_MCP_AUTH_TOKEN) en cualquier despliegue compartido.";

/// Parse `argv`, keeping WHERE the bearer token came from (#3195, S1).
///
/// `Args::parse()` is `Args::command().get_matches()` followed by
/// `from_arg_matches`, so this is the same parse with the same `--help` /
/// `--version` exits and the same clap diagnostics — plus the one fact
/// `Args::parse()` discards: [`ArgMatches::value_source`].
fn parse_from<I, T>(argv: I) -> std::result::Result<(Args, Option<ValueSource>), clap::Error>
where
    I: IntoIterator<Item = T>,
    T: Into<std::ffi::OsString> + Clone,
{
    let matches = Args::command().try_get_matches_from(argv)?;
    let source = matches.value_source("auth_token");
    Ok((Args::from_arg_matches(&matches)?, source))
}

/// Parse the process argv, exiting exactly as `Args::parse()` would.
fn parse_args() -> (Args, Option<ValueSource>) {
    match parse_from(std::env::args_os()) {
        Ok(parsed) => parsed,
        // `clap::Error::exit` is what keeps `--help`, `--version` and a bad
        // argument at the exit codes and on the stream clap chose for them.
        Err(err) => err.exit(),
    }
}

/// Which of the two argv/env surfaces clap filled `--auth-token` from (#3195).
///
/// `--auth-token` and `WEBFANG_MCP_AUTH_TOKEN` share ONE clap field, so the
/// parsed value alone cannot say which surface produced it. Handing the
/// distinction to [`resolve_auth_token`] is what lets a refusal name the
/// winning surface instead of guessing at it.
fn split_token_sources(
    source: Option<ValueSource>,
    token: Option<&str>,
) -> (Option<&str>, Option<&str>) {
    match source {
        Some(ValueSource::CommandLine) => (token, None),
        Some(ValueSource::EnvVariable) => (None, token),
        // No surface at all: `None`, or a default — and an `Option<String>`
        // has no default to arrive from.
        _ => (None, None),
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .init();

    let (args, token_source) = parse_args();

    // #3195 S1: resolve the credential from its three surfaces before anything
    // else exists, so a misconfiguration is refused before the container is
    // built. The file (if configured) is read exactly here, once.
    let (from_command_line, from_environment) =
        split_token_sources(token_source, args.auth_token.as_deref());
    let resolved = resolve_auth_token(
        from_command_line,
        from_environment,
        args.auth_token_file.as_deref(),
    )?;
    // S2: a configured file that produced no token was not mounted, unreadable
    // or empty. The opt-in is suppressed below so that case can never become
    // an anonymous start — the refusal stays the missing-token one.
    let token_file_unusable = args.auth_token_file.is_some() && resolved.is_none();
    if token_file_unusable {
        tracing::warn!(
            source = AuthTokenSource::File.surface(),
            "the auth token file is missing, unreadable or empty — no token is configured, so \
             startup will be refused with the fail-closed message"
        );
    }
    if let Some(source) = resolved.as_ref().map(|resolved| resolved.source) {
        tracing::debug!(
            source = source.surface(),
            "the bearer token was resolved from a startup surface"
        );
    }
    let auth_token = resolved.map(|resolved| resolved.token);

    // REQ-06: fail fast on a tokenless non-loopback bind, before building any
    // container/downloader. #1611 G-18 adds the second refusal: with the
    // fail-closed default, "no token AND no opt-in" is a misconfiguration too,
    // and a server that starts and then 401s everything looks like a broken
    // deployment.
    require_auth_or_explicit_anonymous(
        args.bind,
        auth_token.is_some(),
        args.allow_anonymous && !token_file_unusable,
    )?;
    // Same fail-fast discipline for the session admission cap (REQ-06's
    // rationale, one knob over): a zero cap is rejected here, before the
    // container/downloader exist, not at the composition below.
    let max_sessions = require_positive_max_sessions(args.max_sessions)?;
    let session_cap_window_secs =
        require_positive_session_cap_window(args.session_cap_window_secs)?;
    if args.bind.ip().is_loopback() && auth_token.is_none() {
        tracing::warn!(
            user_message = ANONYMOUS_START_WARNING,
            "MCP server starting on loopback with anonymous access explicitly allowed \
             (development mode) — every local process may call every tool"
        );
    }

    // #1611 G-21: the transport carries no TLS, so a routable bind sends the
    // bearer token in cleartext. Said once, here, where the operator is looking
    // at startup output.
    if let Some(warning) = plaintext_bind_warning(args.bind) {
        tracing::warn!(
            bind = %args.bind,
            user_message = warning,
            "MCP server is bound to a non-loopback address over a plaintext transport"
        );
    }

    // Build the container FAST — no model resolution happens here (#759).
    // Nothing is wired in the background any more: the local stack is gone,
    // there is no local model to load, and the embedding port is either
    // present (a configured remote provider) or absent (an honest per-call
    // error). A construction failure propagates as a
    // typed error to the supervisor: stderr message + exit code, never a
    // panic backtrace (#1123).
    let container =
        Arc::new(build_container().await.map_err(|e| {
            anyhow::anyhow!("No se pudo crear el contenedor del servidor MCP: {e}")
        })?);

    // Shared composition root (#1300) + the DOM inspector this binary ships
    // (#1294 NS-01). The bounded shared Downloader comes from `build_mcp_state`
    // — the same budget-derived cache policy as the CLI, never the legacy
    // unbounded `Downloader::new` path (#1120).
    let state = build_state(container, args.export_roots)?;

    let opts = ServerOptions {
        request_timeout_secs: args.timeout_secs,
        body_limit_bytes: args.body_limit,
        rate_per_second: args.rate,
        rate_burst: args.burst,
        auth_token,
        allow_anonymous: args.allow_anonymous,
        max_sessions,
        session_cap_window_secs,
    };

    // Disable SSRF for testing with env var, otherwise use default (enabled)
    if std::env::var(WEBFANG_MCP_DISABLE_SSRF_ENV).is_ok() {
        tracing::debug!("SSRF protection disabled (test mode)");
    }

    start_mcp_server(state, args.bind, opts).await
}

#[cfg(test)]
#[path = "mcp_server_http/tests.rs"]
mod tests;
