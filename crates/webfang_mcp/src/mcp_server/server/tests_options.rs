//! Tests extracted from the `server.rs` hub by topic (PR 1 of #2584, pure move).
//! Bodies are verbatim from the original inline test module.

use super::{
    plaintext_bind_warning, require_auth_for_external_bind, require_auth_or_explicit_anonymous,
    resolve_auth_token, AuthTokenSource, ServerOptions, AUTH_TOKEN_FILE_ENV, DEFAULT_MAX_SESSIONS,
    DEFAULT_SESSION_CAP_WINDOW_SECS,
};
use crate::mcp_server::McpState;
use std::net::SocketAddr;
use webfang_core::config::Config;
use webfang_core::di::{Container, ContainerExt};

#[cfg_attr(
    miri,
    ignore = "Container::new creates HttpClient with btls-sys FFI (unsupported by Miri)"
)]
#[test]
fn test_server_options_default() {
    let opts = ServerOptions::default();
    assert_eq!(opts.request_timeout_secs, 30);
    assert_eq!(opts.body_limit_bytes, 10 * 1024 * 1024);
    assert_eq!(opts.rate_per_second, 10);
    assert_eq!(opts.rate_burst, 20);
    assert!(opts.auth_token.is_none());
    // #1611 G-18: the shipped default is fail-CLOSED. Pinned here because
    // every integration suite that drives a token-less router has to opt
    // in explicitly, and a flipped default would fail all of them at once
    // — this row is what makes that flip loud rather than mysterious.
    assert!(
        !opts.allow_anonymous,
        "no token configured must not mean anonymous access"
    );
    assert_eq!(opts.max_sessions.get(), DEFAULT_MAX_SESSIONS);
    assert_eq!(
        opts.session_cap_window_secs.get(),
        DEFAULT_SESSION_CAP_WINDOW_SECS
    );
}

// ------------------------------------------------------------------
// F6 session admission cap (#1611)
// ------------------------------------------------------------------

/// The defaults are load-bearing for every other suite: `ServerOptions::default()`
/// is what all the integration tests build, so a default low enough to shed
/// honest traffic would fail the whole crate, and a default high enough to
/// never bind would silently disable the cap. Pinned here, next to the
/// constants, because both are otherwise only observable through a 429.
#[tokio::test]
async fn test_cancel_token_propagates_to_clones() {
    let config = Config::default();
    let container = Container::from_config(config).await.unwrap();
    let state = McpState::new(container);
    let state2 = state.clone();

    // Cancel through one clone, observe via the other.
    state.shutdown_signal();
    assert!(state2.cancel_token.is_cancelled());
}

/// REQ-06: loopback binds stay token-free by default (dev mode).
#[test]
fn require_auth_loopback_no_token_is_ok() {
    let bind: SocketAddr = "127.0.0.1:8080".parse().unwrap();
    assert!(require_auth_for_external_bind(bind, false).is_ok());
}

/// REQ-06: IPv6 loopback (`::1`) counts as loopback.
#[test]
fn require_auth_loopback_v6_no_token_is_ok() {
    let bind: SocketAddr = "[::1]:8080".parse().unwrap();
    assert!(require_auth_for_external_bind(bind, false).is_ok());
}

/// REQ-06: tokenless non-loopback binds fail fast with a Spanish message
/// that names the bind address and the token options.
#[test]
fn require_auth_non_loopback_no_token_is_err() {
    for addr in ["0.0.0.0:8080", "192.168.1.10:8080"] {
        let bind: SocketAddr = addr.parse().unwrap();
        match require_auth_for_external_bind(bind, false) {
            Err(e) => {
                let msg = e.to_string();
                assert!(msg.contains(addr), "message must name the bind: {msg}");
                assert!(
                    msg.contains("token"),
                    "message must mention the token: {msg}"
                );
            },
            Ok(()) => panic!("{addr} must be rejected without a token"),
        }
    }
}

/// REQ-06: a token present lifts the non-loopback restriction.
#[test]
fn require_auth_non_loopback_with_token_is_ok() {
    let bind: SocketAddr = "0.0.0.0:8080".parse().unwrap();
    assert!(require_auth_for_external_bind(bind, true).is_ok());
}

/// #1611 G-18: the fail-closed startup guard, all three cases.
///
/// The third is the regression row for the finding: "no token, no opt-in"
/// used to START, and a server that starts unauthenticated is the whole
/// of the vulnerability. Failing here — before the container exists —
/// turns it into an operator message that names both fixes.
/// #1611 G-21 requires the fail-closed startup guard, and #1611 G-18 makes
/// it symmetric: anonymous operation is loopback-only, and a routable bind
/// additionally gets [`plaintext_bind_warning`] because this transport has
/// no TLS and the bearer token would cross the network in cleartext.
#[test]
fn require_auth_or_explicit_anonymous_covers_all_three_configurations() {
    let loopback: SocketAddr = "127.0.0.1:8080".parse().unwrap();
    let routable: SocketAddr = "0.0.0.0:8080".parse().unwrap();

    // A token always starts, on any bind.
    assert!(require_auth_or_explicit_anonymous(loopback, true, false).is_ok());
    assert!(require_auth_or_explicit_anonymous(routable, true, false).is_ok());
    assert!(require_auth_or_explicit_anonymous(routable, true, true).is_ok());

    // The explicit opt-in is the development mode, and stays local.
    assert!(require_auth_or_explicit_anonymous(loopback, false, true).is_ok());
    assert!(
        require_auth_or_explicit_anonymous(routable, false, true).is_err(),
        "anonymous operation on a routable bind is still refused (REQ-06)"
    );

    // The shipped default: no token and no opt-in does not start.
    match require_auth_or_explicit_anonymous(loopback, false, false) {
        Err(e) => {
            let msg = e.to_string();
            assert!(msg.contains("127.0.0.1:8080"), "names the bind: {msg}");
            assert!(msg.contains("--auth-token"), "names the token: {msg}");
            assert!(msg.contains("--allow-anonymous"), "names the opt-in: {msg}");
        },
        Ok(()) => panic!("a token-less, opt-in-less bind must be refused"),
    }
}

/// #1611 G-21: a routable bind is warned about, a loopback bind is not —
/// the difference is whether the credential can leave the host at all.
#[test]
fn a_routable_bind_is_warned_about_and_a_loopback_bind_is_not() {
    for addr in ["127.0.0.1:8080", "[::1]:8080", "localhost:1"] {
        let Ok(bind) = addr.parse::<SocketAddr>() else {
            // A name that does not parse as a SocketAddr is not a bind the
            // binary can produce; `localhost` is covered by the two above.
            continue;
        };
        assert_eq!(plaintext_bind_warning(bind), None, "{addr}");
    }
    for addr in ["0.0.0.0:8080", "192.168.1.10:8080"] {
        let bind: SocketAddr = addr.parse().unwrap();
        let warning = plaintext_bind_warning(bind)
            .unwrap_or_else(|| panic!("{addr} must carry the plaintext warning"));
        assert!(
            warning.contains("TLS"),
            "the warning names the fix: {warning}"
        );
    }
}

// ------------------------------------------------------------------
// Auth token sources (#3195) — the argv-boundary resolution
// ------------------------------------------------------------------

/// Write `contents` to `name` inside `dir` and hand back the path.
fn token_file(dir: &tempfile::TempDir, name: &str, contents: &str) -> std::path::PathBuf {
    let path = dir.path().join(name);
    std::fs::write(&path, contents).expect("the token file is written");
    path
}

/// #3195 S1: a file is a first-class token source — read once at startup,
/// trailing newline trimmed — and the stated precedence is `--auth-token`, then
/// `WEBFANG_MCP_AUTH_TOKEN`, then the file.
///
/// The env/flag half reaches the resolver already split by the binary
/// (`ArgMatches::value_source`), so this is the argv boundary's decision table
/// in library form.
#[test]
fn the_token_file_is_read_and_precedence_is_flag_then_env_then_file() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = token_file(&dir, "token", "from-file\n");
    let file = Some(path.as_path());

    // The file alone supplies the token, trimmed of the newline a mount adds.
    let resolved = resolve_auth_token(None, None, file)
        .expect("a readable file resolves")
        .expect("a file source is a token");
    assert_eq!(
        resolved.token, "from-file",
        "the trailing newline is trimmed"
    );
    assert_eq!(resolved.source, AuthTokenSource::File);

    // The env twin outranks the file. Both carry the same credential, so this
    // pins WHICH surface wins, not what it happens to contain.
    let resolved = resolve_auth_token(None, Some("from-file"), file)
        .expect("an agreeing env token resolves")
        .expect("an env source is a token");
    assert_eq!(resolved.token, "from-file");
    assert_eq!(resolved.source, AuthTokenSource::Environment);

    // The flag outranks the env twin.
    let resolved = resolve_auth_token(Some("from-flag"), Some("from-env"), None)
        .expect("an agreeing pair resolves")
        .expect("a flag source is a token");
    assert_eq!(resolved.token, "from-flag");
    assert_eq!(resolved.source, AuthTokenSource::CommandLine);

    // A flag and a file that agree are not a conflict.
    let agreeing = token_file(&dir, "same", "from-flag");
    let resolved = resolve_auth_token(Some("from-flag"), None, Some(agreeing.as_path()))
        .expect("agreeing surfaces resolve")
        .expect("a flag source is a token");
    assert_eq!(resolved.source, AuthTokenSource::CommandLine);

    // Nothing configured stays nothing — the fail-closed default is not the
    // resolver's business, it is the guard's.
    assert!(
        resolve_auth_token(None, None, None)
            .expect("no source is not an error")
            .is_none(),
        "no surface configured must stay tokenless"
    );
}

/// #3195 S1: two surfaces that disagree in a way that matters fail closed, and
/// the error names the WINNER — the surface whose value would have been used.
#[test]
fn disagreeing_sources_are_refused_naming_the_winning_surface() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = token_file(&dir, "token", "from-file");
    let mounted = path.to_str().expect("a UTF-8 temp path").to_string();

    for (flag, env, winner) in [
        (Some("from-flag"), None, "--auth-token"),
        (None, Some("from-env"), "WEBFANG_MCP_AUTH_TOKEN"),
    ] {
        let err = resolve_auth_token(flag, env, Some(path.as_path()))
            .expect_err("two different credentials must not be resolved silently")
            .to_string();
        assert!(
            err.contains(winner),
            "the error must name the winning surface {winner}: {err}"
        );
        assert!(
            err.contains("--auth-token-file"),
            "and the surface it beat: {err}"
        );
        assert!(
            !err.contains("from-file") && !err.contains("from-flag") && !err.contains("from-env"),
            "no credential may appear in the refusal: {err}"
        );
        assert!(
            !err.contains(mounted.as_str()),
            "no mount path may appear in the refusal (S3): {err}"
        );
    }

    // The env twin's own message names the variable an operator has to edit,
    // not the flag the binary also exposes.
    let err = resolve_auth_token(None, Some("from-env"), Some(path.as_path()))
        .expect_err("different credentials are refused")
        .to_string();
    assert!(
        err.contains(AUTH_TOKEN_FILE_ENV),
        "the refusal names the file surface's env twin too: {err}"
    );
}

/// #3195 S2: a missing, unreadable or EMPTY file yields NO token, and the
/// refusal a token-less startup then produces is identical to the one a
/// missing token produces — because it is the same guard, with the same
/// inputs, not a second message that could drift.
#[test]
fn an_unusable_token_file_yields_no_token_and_the_missing_token_refusal() {
    let dir = tempfile::tempdir().expect("temp dir");
    let empty = token_file(&dir, "empty", "\n \n");
    let missing = dir.path().join("never-mounted").join("token");
    // A directory is readable as a path and unreadable as a file: the
    // deterministic "unreadable" case (no permission bits, no root).
    let unreadable = dir.path().to_path_buf();
    let bind: SocketAddr = "127.0.0.1:8080".parse().expect("loopback parses");

    let tokenless_refusal = require_auth_or_explicit_anonymous(bind, false, false)
        .expect_err("the shipped default refuses to start")
        .to_string();

    for (label, path) in [
        ("empty", empty),
        ("missing", missing.clone()),
        ("unreadable", unreadable),
    ] {
        let resolved = resolve_auth_token(None, None, Some(path.as_path()))
            .expect("an unusable file is not a resolver error — it is the missing-token path");
        assert!(
            resolved.is_none(),
            "{label}: an unusable token file must not yield a token"
        );

        let refusal = require_auth_or_explicit_anonymous(bind, resolved.is_some(), false)
            .expect_err("a token-less startup is refused")
            .to_string();
        assert_eq!(
            refusal, tokenless_refusal,
            "{label}: the refusal must be the message a missing token produces"
        );
    }

    // A higher-precedence source does not rescue an unusable mount: the file
    // was configured, so the deployment asked for that path to be checked.
    let resolved = resolve_auth_token(Some("from-flag"), None, Some(missing.as_path()))
        .expect("an unusable file is not a resolver error");
    assert!(
        resolved.is_none(),
        "an unusable mounted file must not fall back to a stale flag value"
    );
}

// ------------------------------------------------------------------
// F2 panic containment (#1611) — the HTTP-layer mapping
// ------------------------------------------------------------------
