#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

//! MCP authentication is fail-closed by default — #1611, G-18.
//!
//! The finding was that `expected_token: None` passed EVERY request, so the
//! shipped configuration (loopback bind, no token) meant "anyone who can open a
//! socket may use every scraper tool". That is a fail-open default for a
//! security boundary, and this suite pins the fix: an unset credential is now a
//! REFUSAL, and anonymous operation is an opt-in a developer has to ask for.
//!
//! The rows that must not regress:
//!
//! 1. the default refuses everything, including a well-formed `initialize`;
//! 2. the refusal is a bare `401` with no session allocated;
//! 3. the opt-in restores token-less operation (the development mode);
//! 4. a configured token is required even when the opt-in is also set —
//!    "anonymous allowed" must never mean "the configured token is optional";
//! 5. a session opened while authenticated keeps working when the client
//!    presents its token on every request, and stops working when it does not.
//!
//! #3195 adds the file source and pins the four S4 behaviours: the two the
//! rows above already cover are cited in that issue's PR body, and the rows
//! below cover the rest (a foreign `Host`, a preflight, the startup refusal).
//!
//! Every test drives the REAL router through a real listener: auth is a layer
//! in a mounted stack, and only a mounted stack has an order.
//!
//! Run: `cargo nextest run -p webfang_mcp --features mcp --test mcp_auth_fail_closed_test`

#![cfg(feature = "mcp")]

mod common;
use common::{initialize_body, mcp_request, post_mcp, start_server_with_options, MCP_ACCEPT};

use serde_json::json;
use webfang_mcp::mcp_server::server::{
    require_auth_or_explicit_anonymous, resolve_auth_token, AuthTokenSource, ServerOptions,
};
use wreq::Client;

const TOKEN: &str = "g18-integration-token";

/// The shipped default, spelled out rather than inherited: this is exactly what
/// an operator gets for running the binary with no flags.
async fn start_default_server() -> (String, tokio::task::JoinHandle<()>) {
    start_server_with_options(ServerOptions::default()).await
}

/// The finding's regression row: with no token configured and no opt-in, a
/// well-formed `initialize` is REFUSED. It used to be served — that single
/// status change is the fix.
#[tokio::test]
async fn the_default_configuration_refuses_every_request() {
    let (base_url, _handle) = start_default_server().await;
    let client = Client::new();

    let (status, _, session) =
        post_mcp(&client, &base_url, &initialize_body("auth-test"), None).await;
    assert_eq!(
        status, 401,
        "a token-less default must refuse, not serve: {status}"
    );
    assert!(
        session.is_none(),
        "a refused request must not allocate a session: {session:?}"
    );

    // Presenting an arbitrary credential changes nothing: there is nothing
    // configured to compare it against.
    let (status, _, _) = post_mcp(
        &client,
        &base_url,
        &initialize_body("auth-test"),
        Some("guessed-token"),
    )
    .await;
    assert_eq!(status, 401, "an invented credential buys nothing");
}

/// The development mode still exists — it is now something a developer asks for
/// rather than something they get by configuring nothing.
#[tokio::test]
async fn the_explicit_opt_in_restores_token_less_operation() {
    let (base_url, _handle) = start_server_with_options(ServerOptions {
        allow_anonymous: true,
        ..Default::default()
    })
    .await;
    let client = Client::new();

    let (status, _, session) =
        post_mcp(&client, &base_url, &initialize_body("auth-test"), None).await;
    assert_eq!(status, 200, "the opted-in development mode must serve");
    assert!(session.is_some(), "and it must be a real session");
}

/// The opt-in is ignored while a token is configured: a deployment that set a
/// token did not ask for anonymous access, and "anonymous allowed" must never
/// degrade into "the configured token is optional".
#[tokio::test]
async fn a_configured_token_is_required_even_with_the_opt_in() {
    let (base_url, _handle) = start_server_with_options(ServerOptions {
        auth_token: Some(TOKEN.to_string()),
        allow_anonymous: true,
        ..Default::default()
    })
    .await;
    let client = Client::new();

    let (status, _, _) = post_mcp(&client, &base_url, &initialize_body("auth-test"), None).await;
    assert_eq!(status, 401, "no header, no service — opt-in or not");

    let (status, _, session) = post_mcp(
        &client,
        &base_url,
        &initialize_body("auth-test"),
        Some(TOKEN),
    )
    .await;
    assert_eq!(status, 200, "the configured token still works");
    assert!(session.is_some());
}

/// Authentication is per REQUEST, not per session: a client that opened a
/// session with its token still loses access the moment it stops presenting
/// one. Pinned because the alternative reading — "the session is the
/// credential" — is the one a caller would silently assume.
#[tokio::test]
async fn an_established_session_still_needs_the_token_on_every_request() {
    let (base_url, _handle) = start_server_with_options(ServerOptions {
        auth_token: Some(TOKEN.to_string()),
        ..Default::default()
    })
    .await;
    let client = Client::new();

    let (status, _, session) = post_mcp(
        &client,
        &base_url,
        &initialize_body("auth-test"),
        Some(TOKEN),
    )
    .await;
    assert_eq!(status, 200);
    let session_id = session.expect("an authenticated initialize returns a session");

    let body = mcp_request("tools/list", json!({}));
    let authenticated = client
        .post(format!("{base_url}/mcp"))
        .header("Content-Type", "application/json")
        .header("Accept", MCP_ACCEPT)
        .header("mcp-session-id", &session_id)
        .header("Authorization", format!("Bearer {TOKEN}"))
        .json(&body)
        .send()
        .await
        .expect("request should be sent");
    assert_eq!(authenticated.status().as_u16(), 200);

    let anonymous = client
        .post(format!("{base_url}/mcp"))
        .header("Content-Type", "application/json")
        .header("Accept", MCP_ACCEPT)
        .header("mcp-session-id", &session_id)
        .json(&body)
        .send()
        .await
        .expect("request should be sent");
    assert_eq!(
        anonymous.status().as_u16(),
        401,
        "the session id is not a credential"
    );
}

// ======================================================================
// #3195 — the file source (S1/S2) and the four S4 behaviours
// ======================================================================

/// Spawn the real `webfang-mcp` HTTP binary with a clean auth environment.
///
/// A spawned child inherits this process's environment, so every credential
/// surface is removed explicitly: a stray `WEBFANG_MCP_AUTH_TOKEN` in the CI
/// shell would otherwise make the startup-refusal rows pass for the wrong
/// reason (a token *was* configured).
fn run_http_binary(args: &[&str]) -> std::process::Output {
    let mut cmd = std::process::Command::new(env!("CARGO_BIN_EXE_webfang-mcp"));
    cmd.args(args);
    for surface in [
        "WEBFANG_MCP_AUTH_TOKEN",
        "WEBFANG_MCP_AUTH_TOKEN_FILE",
        "WEBFANG_MCP_ALLOW_ANONYMOUS",
    ] {
        cmd.env_remove(surface);
    }
    cmd.output().expect("spawn the webfang-mcp binary")
}

/// The `Error: …` line of a refused startup: the fail-closed message itself,
/// separated from any tracing line that explains WHY no token was available.
fn error_line(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    text.lines()
        .find(|line| line.starts_with("Error: "))
        .map(String::from)
        .unwrap_or_else(|| panic!("no `Error:` line in stderr: {text}"))
}

/// #3195 S1 + S2: a token read from a file authenticates exactly like the flag
/// form, an unreadable file fails closed — and the path never leaks.
#[tokio::test]
async fn auth_token_from_file_is_accepted_and_an_unreadable_file_fails_closed() {
    let dir = tempfile::TempDir::new().expect("temp dir for the token file");
    let path = dir.path().join("auth-token");
    // A mount that appends a newline is the canonical shape.
    std::fs::write(&path, format!("{TOKEN}\n")).expect("the token file is written");

    let resolved = resolve_auth_token(None, None, Some(path.as_path()))
        .expect("a readable token file resolves")
        .expect("a token file is a token source");
    assert_eq!(resolved.token, TOKEN, "the mounted newline is trimmed");
    assert_eq!(resolved.source, AuthTokenSource::File);

    // ACCEPTED: the file's token is the credential the real router requires.
    let (base_url, _handle) = start_server_with_options(ServerOptions {
        auth_token: Some(resolved.token),
        ..Default::default()
    })
    .await;
    let client = Client::new();

    let (status, _, _) = post_mcp(&client, &base_url, &initialize_body("auth-file"), None).await;
    assert_eq!(
        status, 401,
        "a token from a file is still required on EVERY request"
    );

    let (status, _, session) = post_mcp(
        &client,
        &base_url,
        &initialize_body("auth-file"),
        Some(TOKEN),
    )
    .await;
    assert_eq!(status, 200, "the token read from the file authenticates");
    assert!(session.is_some(), "and it opens a real session");

    // FAIL CLOSED: a path that was never mounted yields no token, and the
    // startup that follows it is refused.
    let missing = dir.path().join("not-mounted").join("auth-token");
    let unresolved = resolve_auth_token(None, None, Some(missing.as_path()))
        .expect("an unusable file is not a resolver error — it is the missing-token path");
    assert!(
        unresolved.is_none(),
        "an unreadable token file must not yield a token"
    );
    let bind: std::net::SocketAddr = "127.0.0.1:8080".parse().expect("loopback parses");
    require_auth_or_explicit_anonymous(bind, unresolved.is_some(), false)
        .expect_err("a startup whose token file could not be read is refused");
}

/// #3195 S2, at the process boundary: an unusable mount refuses to start even
/// when anonymous operation was explicitly asked for, and the refusal is the
/// SAME message a missing token produces — so a deployment whose mount is not
/// ready can never come up unauthenticated.
#[test]
fn an_unusable_token_file_never_starts_anonymously() {
    let dir = tempfile::TempDir::new().expect("temp dir for the token file");
    let empty = dir.path().join("empty-token");
    std::fs::write(&empty, "\n \n").expect("the empty token file is written");
    let empty = empty.to_str().expect("the temp path is UTF-8").to_string();

    let with_file = run_http_binary(&[
        "--bind",
        "127.0.0.1:1",
        "--allow-anonymous",
        "--auth-token-file",
        &empty,
    ]);
    let tokenless = run_http_binary(&["--bind", "127.0.0.1:1"]);

    let stderr = String::from_utf8_lossy(&with_file.stderr).to_string();
    assert_eq!(
        with_file.status.code(),
        Some(1),
        "an unusable mount must not start, not even anonymously: {stderr}"
    );
    assert_eq!(
        error_line(&with_file.stderr),
        error_line(&tokenless.stderr),
        "the refusal must be the message a missing token produces"
    );
    assert!(
        stderr.contains("--auth-token-file"),
        "the log names the surface that failed: {stderr}"
    );
    assert!(
        !stderr.contains(&empty),
        "the log never prints the mount path (S3): {stderr}"
    );
}

/// #3195 S4 (4): a tokenless non-loopback bind is a STARTUP refusal — the
/// process never binds, never serves, and exits 1.
#[test]
fn a_tokenless_non_loopback_bind_exits_1() {
    let output = run_http_binary(&["--bind", "0.0.0.0:1"]);
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    assert_eq!(
        output.status.code(),
        Some(1),
        "a routable bind without a token must exit 1: {stderr}"
    );
    let line = error_line(&output.stderr);
    assert!(
        line.contains("0.0.0.0:1"),
        "the refusal names the bind: {line}"
    );
    assert!(line.contains("--auth-token"), "and the fix: {line}");
    assert!(
        line.contains("WEBFANG_MCP_AUTH_TOKEN"),
        "and its env twin: {line}"
    );
}

/// #3195 S4 (2): rmcp's OWN `Host` check, pinned by the observable response
/// rather than re-implemented here. The loopback authority the client really
/// sends is served; the identical request under a foreign `Host` is `403`.
#[tokio::test]
async fn a_foreign_host_header_is_refused_with_403() {
    let (base_url, _handle) = start_server_with_options(ServerOptions {
        auth_token: Some(TOKEN.to_string()),
        ..Default::default()
    })
    .await;
    let client = Client::new();
    let authority = base_url
        .strip_prefix("http://")
        .expect("the harness binds plain HTTP")
        .to_string();

    let foreign = client
        .post(format!("{base_url}/mcp"))
        .header("Content-Type", "application/json")
        .header("Accept", MCP_ACCEPT)
        .header("Authorization", format!("Bearer {TOKEN}"))
        .header("Host", "attacker.example.com")
        .json(&initialize_body("host-test"))
        .send()
        .await
        .expect("a refused Host is a response, not a transport failure");
    assert_eq!(
        foreign.status().as_u16(),
        403,
        "a foreign Host must be refused (DNS-rebinding guard)"
    );

    // The same request with the real authority is served, so the 403 above is
    // about the header — not about the token, the body or the endpoint.
    let loopback = client
        .post(format!("{base_url}/mcp"))
        .header("Content-Type", "application/json")
        .header("Accept", MCP_ACCEPT)
        .header("Authorization", format!("Bearer {TOKEN}"))
        .header("Host", authority)
        .json(&initialize_body("host-test"))
        .send()
        .await
        .expect("request should be sent");
    assert_eq!(
        loopback.status().as_u16(),
        200,
        "the loopback authority is served"
    );
}

/// #3195 S4 (3): a CORS preflight is refused like any other unauthenticated
/// request — `401`, and with NO `Access-Control-Allow-*` headers, so a browser
/// learns nothing it could act on.
#[tokio::test]
async fn a_preflight_request_is_refused_with_401_and_no_cors_headers() {
    let (base_url, _handle) = start_server_with_options(ServerOptions {
        auth_token: Some(TOKEN.to_string()),
        ..Default::default()
    })
    .await;

    let response = Client::new()
        .request(wreq::Method::OPTIONS, format!("{base_url}/mcp"))
        .header("Origin", "https://app.example.com")
        .header("Access-Control-Request-Method", "POST")
        .header(
            "Access-Control-Request-Headers",
            "authorization, content-type",
        )
        .send()
        .await
        .expect("a preflight is answered, not dropped");

    assert_eq!(
        response.status().as_u16(),
        401,
        "a preflight is not an unauthenticated free pass"
    );
    for header in [
        "access-control-allow-origin",
        "access-control-allow-methods",
        "access-control-allow-headers",
        "access-control-allow-credentials",
        "access-control-expose-headers",
    ] {
        assert!(
            response.headers().get(header).is_none(),
            "a refused preflight must not carry {header}"
        );
    }
}
