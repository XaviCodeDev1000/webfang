use super::*;

/// The argv fixture every redaction row shares: all non-secret knobs at the
/// values the binary's defaults produce, so a row states only the
/// credential fields it is about. Repeating the whole literal per row is
/// also what the duplication ratchet counts (#2559).
fn args_fixture(
    auth_token: Option<&str>,
    auth_token_file: Option<std::path::PathBuf>,
    allow_anonymous: bool,
) -> Args {
    Args {
        bind: DEFAULT_MCP_ADDR.parse().expect("default bind parses"),
        timeout_secs: 30,
        body_limit: 10_485_760,
        rate: 10,
        burst: 20,
        max_sessions: DEFAULT_MAX_SESSIONS,
        session_cap_window_secs: DEFAULT_SESSION_CAP_WINDOW_SECS,
        auth_token: auth_token.map(String::from),
        auth_token_file,
        allow_anonymous,
        export_roots: Vec::new(),
    }
}

/// #1294 NS-01: this transport's composition root must ship an inspector.
///
/// The claim is narrow on purpose — wiring, not behavior: what the helper
/// returns is pinned next to it in `mcp_server/mod.rs`. Nothing in the tree
/// asserted this before, which is why the field could stay `None` in every
/// production MCP process while its unit tests kept passing.
#[tokio::test]
async fn http_composition_root_wires_an_inspector() {
    let config = webfang_core::config::Config::default();
    let container = Arc::new(
        webfang_core::di::Container::new(config.crawler, config.scraper)
            .await
            .expect("container creation failed"),
    );
    let state = build_state(container, Vec::new()).expect("HTTP state composes");
    assert!(
        state.inspector.is_some(),
        "the HTTP server must wire a DOM inspector; a `None` here silences every \
             selector diagnostic an MCP client asks for"
    );
}

/// Same contract as the stdio transport: `--export-roots` must survive the
/// composition root (#696 fail-closed allowlist). Pinned on both because both
/// now build their state through a helper that could drop an argument.
#[tokio::test]
async fn http_composition_root_keeps_the_export_roots_contract() {
    let config = webfang_core::config::Config::default();
    let container = Arc::new(
        webfang_core::di::Container::new(config.crawler, config.scraper)
            .await
            .expect("container creation failed"),
    );
    let roots = vec![std::path::PathBuf::from("/srv/allowed")];

    let state = build_state(container, roots.clone()).expect("HTTP state composes");
    assert_eq!(
        state.allowed_export_roots.as_slice(),
        roots.as_slice(),
        "HTTP must honor --export-roots / WEBFANG_MCP_EXPORT_ROOTS (#696)"
    );
}

/// #1611 F6: a zero cap fails fast at the argv boundary with an English
/// message naming both configuration surfaces. The old `CategoryLimits`
/// clamp made a zero limit silently mean 1 and hid the misconfiguration —
/// pinning the refusal is what keeps that from coming back here.
#[test]
fn zero_session_cap_is_refused_with_an_english_message() {
    let err = require_positive_max_sessions(0)
        .expect_err("a cap of zero must be refused, not clamped")
        .to_string();
    assert!(
        err.contains("--max-sessions"),
        "message must name the flag: {err}"
    );
    assert!(
        err.contains("WEBFANG_MCP_MAX_SESSIONS"),
        "message must name the env var: {err}"
    );
    assert_eq!(
        require_positive_max_sessions(1)
            .expect("one is valid")
            .get(),
        1
    );
    assert_eq!(
        require_positive_max_sessions(64).expect("valid cap").get(),
        64
    );
}

/// A magnitude is a misconfiguration too, and a much more expensive one:
/// the cap pre-reserves its deque to the accepted maximum, so
/// `--max-sessions 1000000000` is a ~16 GB `Instant` reservation that
/// aborts the process with a raw allocator message — the exact failure the
/// fail-fast discipline above exists to prevent, arriving one step later.
#[test]
fn an_absurd_session_cap_is_refused_with_an_english_message() {
    let err = require_positive_max_sessions(MAX_ALLOWED_SESSIONS_CAP + 1)
        .expect_err("a cap above the ceiling must be refused, not accepted")
        .to_string();
    assert!(
        err.contains("--max-sessions"),
        "message must name the flag: {err}"
    );
    assert!(
        err.contains("WEBFANG_MCP_MAX_SESSIONS"),
        "message must name the env var: {err}"
    );
    assert!(
        err.contains(&MAX_ALLOWED_SESSIONS_CAP.to_string()),
        "message must name the accepted ceiling: {err}"
    );
    // The ceiling itself is valid — the bound must not drift into rejecting
    // the largest value the crate documents as accepted.
    assert_eq!(
        require_positive_max_sessions(MAX_ALLOWED_SESSIONS_CAP)
            .expect("the ceiling is accepted")
            .get(),
        MAX_ALLOWED_SESSIONS_CAP
    );
}

/// Same for the window: zero would mean "never release a slot", i.e. a
/// lifetime cap nobody asked for.
#[test]
fn zero_session_cap_window_is_refused_with_an_english_message() {
    let err = require_positive_session_cap_window(0)
        .expect_err("a zero window must be refused, not clamped")
        .to_string();
    assert!(
        err.contains("--session-cap-window-secs"),
        "message must name the flag: {err}"
    );
    assert!(
        err.contains("WEBFANG_MCP_SESSION_CAP_WINDOW_SECS"),
        "message must name the env var: {err}"
    );
    assert_eq!(
        require_positive_session_cap_window(1)
            .expect("one second is valid")
            .get(),
        1
    );
}

/// Run `f` with an in-memory `tracing` subscriber and return what it logged.
///
/// The warning is an operator-facing event, not a return value, so a test
/// that only checks the returned `NonZeroU64` would pass with the warning
/// deleted — which is the whole behavior here.
fn capture_logs(f: impl FnOnce()) -> String {
    use std::sync::{Arc, Mutex};

    /// Shared sink behind the subscriber's writer.
    #[derive(Clone, Default)]
    struct Buffer(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for Buffer {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0
                .lock()
                .expect("capture buffer lock is not poisoned")
                .write(bytes)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            self.0
                .lock()
                .expect("capture buffer lock is not poisoned")
                .flush()
        }
    }

    let buffer = Buffer::default();
    let sink = buffer.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(move || sink.clone())
        .finish();
    tracing::subscriber::with_default(subscriber, f);
    let bytes = buffer
        .0
        .lock()
        .expect("capture buffer lock is not poisoned")
        .clone();
    String::from_utf8(bytes).expect("tracing writes UTF-8")
}

/// A window shorter than rmcp's keep-alive is accepted, but the operator
/// is told: from then on the cap bounds the creation RATE, not the number
/// of live sessions, and a server that looks capped is not.
#[test]
fn a_short_window_warns_in_english_that_live_sessions_are_unbounded() {
    let logs = capture_logs(|| {
        require_positive_session_cap_window(1).expect("one second is still valid");
    });
    assert!(
        logs.contains("live sessions"),
        "the warning must say what stopped being bounded: {logs}"
    );
    assert!(
        logs.contains(&DEFAULT_SESSION_CAP_WINDOW_SECS.to_string()),
        "the warning must name the window that is actually needed: {logs}"
    );
    assert!(
        logs.contains("keep-alive"),
        "the warning must name rmcp's keep-alive, the reason for the number: {logs}"
    );
}

/// And the warning does not fire for a window that does bound live
/// sessions — including the default every deployment starts from.
#[test]
fn a_window_at_or_above_keep_alive_does_not_warn() {
    for window in [
        DEFAULT_SESSION_CAP_WINDOW_SECS,
        DEFAULT_SESSION_CAP_WINDOW_SECS + 60,
    ] {
        let logs = capture_logs(move || {
            require_positive_session_cap_window(window).expect("valid window");
        });
        assert!(
            !logs.contains("keep-alive"),
            "a {window}s window still bounds live sessions, so it must not warn: {logs}"
        );
    }
}

/// #1615 F9: the bearer token must not reach a log line through the argv
/// struct.
///
/// This is the regression row for the finding itself. `--auth-token` /
/// `WEBFANG_MCP_AUTH_TOKEN` lands in `Args.auth_token` as a raw `String`,
/// and a derived `Debug` on this struct rendered it in full — so any
/// `?args`, any `#[instrument]`, any future startup diagnostic dumped the
/// deployment's only credential into stderr. The test asserts on the
/// DEBUG RENDERING, because that is the surface the leak lived on, and it
/// also checks the rendered form still says a token IS configured: an
/// operator diagnosing a 401 needs presence, not the value.
#[test]
fn argv_debug_never_renders_the_bearer_token() {
    let secret = "sk-super-secret-bearer-value-1615";
    let args = args_fixture(Some(secret), None, false);

    let rendered = format!("{args:?}");

    assert!(
        !rendered.contains(secret),
        "the bearer token must never appear in a Debug rendering: {rendered}"
    );
    assert!(
        rendered.contains(REDACTED_CREDENTIAL),
        "the redacted marker must be present so an operator can still see a \
         token IS configured: {rendered}"
    );
    assert!(
        rendered.contains(DEFAULT_MCP_ADDR),
        "redaction must not blind the fields an operator actually reads: {rendered}"
    );
}

/// And the same struct with no token must not print a phantom one.
#[test]
fn argv_debug_shows_no_token_when_none_is_configured() {
    let args = args_fixture(None, None, true);

    let rendered = format!("{args:?}");
    assert!(
        rendered.contains("auth_token: None"),
        "an absent token must read as absent, not as a redacted one: {rendered}"
    );
    assert!(
        !rendered.contains(REDACTED_CREDENTIAL),
        "nothing was configured, so nothing may be marked redacted: {rendered}"
    );
}

/// The composition root hands `args.auth_token` straight to
/// `ServerOptions`, so the library type carries the same guarantee — and
/// this is the row that would fail if someone re-derived `Debug` on
/// `ServerOptions` after fixing only the binary.
#[test]
fn server_options_debug_never_renders_the_bearer_token() {
    let secret = "sk-super-secret-bearer-value-1615";
    let opts = ServerOptions {
        auth_token: Some(secret.to_string()),
        ..Default::default()
    };

    let rendered = format!("{opts:?}");

    assert!(
        !rendered.contains(secret),
        "the bearer token must never appear in a Debug rendering: {rendered}"
    );
    assert!(
        rendered.contains(REDACTED_CREDENTIAL),
        "the redacted marker must be present: {rendered}"
    );
    assert!(
        rendered.contains("request_timeout_secs"),
        "the non-secret knobs stay readable: {rendered}"
    );
}

/// #3195 S3: the file source adds a second secret-shaped fact — the token
/// AND the location of the mount it was read from. Neither may render: a
/// log line that names the configured path tells an attacker where to look.
#[test]
fn argv_debug_never_renders_the_token_file_path_nor_its_token() {
    let secret = "sk-file-sourced-secret-3195";
    let mounted = std::path::PathBuf::from("/srv/webfang/mcp-auth-token-3195");
    let args = args_fixture(Some(secret), Some(mounted.clone()), false);

    let rendered = format!("{args:?}");

    assert!(
        !rendered.contains(secret),
        "the token read from a file must never appear in a Debug rendering: {rendered}"
    );
    assert!(
        !rendered.contains("mcp-auth-token-3195") && !rendered.contains("/srv/webfang"),
        "the mount path is as sensitive as the value: {rendered}"
    );
    assert!(
        rendered.contains(REDACTED_CREDENTIAL),
        "the redacted marker must still say a credential IS configured: {rendered}"
    );
    assert!(
        rendered.contains(DEFAULT_MCP_ADDR),
        "and must not blind the knobs an operator reads: {rendered}"
    );
}

/// #3195 S1 at the ARGV boundary: `--auth-token` and its env twin share one
/// clap field, so `ArgMatches::value_source` is the only thing that can
/// tell them apart, and the flag wins. The file is a separate field and
/// never leaks into that one.
#[test]
fn the_flag_wins_over_the_env_twin_at_the_argv_boundary() {
    {
        let _env = webfang_test_utils::EnvGuard::with(&[("WEBFANG_MCP_AUTH_TOKEN", "from-env")]);
        let (args, source) = parse_from(["webfang-mcp"]).expect("bare argv parses");
        assert_eq!(args.auth_token.as_deref(), Some("from-env"));
        let (flag, env) = split_token_sources(source, args.auth_token.as_deref());
        let resolved = resolve_auth_token(flag, env, None)
            .expect("one surface resolves")
            .expect("the env twin is a token");
        assert_eq!(resolved.source, AuthTokenSource::Environment);
        assert_eq!(resolved.token, "from-env");

        let (args, source) =
            parse_from(["webfang-mcp", "--auth-token", "from-flag"]).expect("flag parses");
        let (flag, env) = split_token_sources(source, args.auth_token.as_deref());
        let resolved = resolve_auth_token(flag, env, None)
            .expect("one surface resolves")
            .expect("the flag is a token");
        assert_eq!(
            resolved.source,
            AuthTokenSource::CommandLine,
            "the flag must win over WEBFANG_MCP_AUTH_TOKEN"
        );
        assert_eq!(resolved.token, "from-flag");
    }

    // The file is its own field: it does not populate `auth_token`, so the
    // precedence above cannot be bypassed by a file that happens to be set.
    let (args, source) = parse_from(["webfang-mcp", "--auth-token-file", "/srv/webfang/x"])
        .expect("the file flag parses");
    assert_eq!(
        args.auth_token_file,
        Some(std::path::PathBuf::from("/srv/webfang/x"))
    );
    assert!(
        args.auth_token.is_none(),
        "the file surface must not populate the argv/env field"
    );
    assert!(matches!(split_token_sources(source, None), (None, None)));

    // And with neither surface set, nothing is configured.
    let _clean = webfang_test_utils::EnvGuard::clean(&["WEBFANG_MCP_AUTH_TOKEN"]);
    let (args, source) = parse_from(["webfang-mcp"]).expect("bare argv parses");
    assert!(args.auth_token.is_none());
    let (flag, env) = split_token_sources(source, args.auth_token.as_deref());
    assert!(
        flag.is_none() && env.is_none(),
        "no surface supplies a token"
    );
}
