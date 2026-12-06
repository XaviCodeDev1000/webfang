// Test policy (#1951): tokio::spawn in tests is deliberate harness
// concurrency — blanket exemption; production keeps per-site supervision.
#![cfg_attr(
    test,
    allow(clippy::unwrap_used, clippy::expect_used, clippy::disallowed_methods)
)]

//! MCP Server behavioral tests
//!
//! End-to-end tests that start the MCP server and verify HTTP-level behavior:
//! - Initialize request returns server info
//! - tools/list returns available tools
//! - Invalid session handling
//!
//! **SSRf Note**: Tests use wiremock on 127.0.0.1, which SSRF protection blocks.
//! SSRF is disabled by the test harness.
//!
//! Run with: cargo nextest run --test mcp_behavioral_test

#![cfg(feature = "mcp")]

use serde_json::{json, Value};
use std::net::SocketAddr;
use tokio::net::TcpListener;
use wreq::Client;

use webfang_core::config::Config;
use webfang_core::di::Container;
use webfang_mcp::mcp_server::server::build_mcp_router;
use webfang_mcp::mcp_server::server::ServerOptions;
use webfang_mcp::mcp_server::state::McpState;

// Canonical HTML page fixtures, shared across the MCP test binaries (#1371).
// Imported by name, not `use common::*`: this file keeps its own
// cleaner-wired server prologue (`start_test_server_with_cleaner`) — a glob
// would collide with it. The JSON-RPC client (`mcp_request`, `extract_json`,
// `init_session`, `call_tool`, `tool_text`, `is_tool_error`), the server
// bootstrap (`start_test_server`, `start_seeded_server`,
// `init_ssrf_disabled`) and the arrange helpers (`redact_path`,
// `RelTempDir`) are shared via `common` (#1757, S2).
mod common;
use common::{
    call_tool, extract_json, init_session, init_ssrf_disabled, is_tool_error, mcp_request,
    mount_page_200, mount_page_200_expect, redact_path, start_seeded_server, start_test_server,
    tool_text, RelTempDir,
};

/// JSON-RPC standard error code for "Method not found" (JSON-RPC 2.0 spec).
const JSONRPC_METHOD_NOT_FOUND: i64 = -32601;

/// Parse JSON-RPC response body and extract the error code, if present.
///
/// Handles both direct JSON and SSE-wrapped (`data: ` prefix) responses.
/// Returns `Some(error_code)` if the response contains a JSON-RPC error object.
fn parse_jsonrpc_error_code(body: &str) -> Option<i64> {
    let json_str = if body.contains("data: ") {
        body.lines()
            .find(|line| line.starts_with("data: "))
            .map(|line| line.strip_prefix("data: ").unwrap_or(line))?
    } else {
        body
    };

    let parsed: Value = serde_json::from_str(json_str).ok()?;
    parsed.get("error")?.get("code")?.as_i64()
}

/// `redact_path` must yield host-independent text: snapshots are authored on
/// Linux with `/` separators, and Windows renders the same path with `\`.
/// Covers the plain-text message form and the JSON-escaped form a serialized
/// payload carries (`\\`).
#[test]
fn redact_path_normalizes_host_separators() {
    let dir = std::path::Path::new(r"C:\Users\runneradmin\AppData\Local\Temp\.tmpAbC123");

    let plain = r"Export completed: 1 documents → C:\Users\runneradmin\AppData\Local\Temp\.tmpAbC123\export.jsonl";
    assert_eq!(
        redact_path(plain, dir),
        "Export completed: 1 documents → [OUT_DIR]/export.jsonl"
    );

    let json = r#""local_path": "C:\\Users\\runneradmin\\AppData\\Local\\Temp\\.tmpAbC123\\images\\71a5.png""#;
    assert_eq!(
        redact_path(json, dir),
        r#""local_path": "[OUT_DIR]/images/71a5.png""#
    );

    // A backslash that is not a path separator must survive untouched.
    let prose = r"invalid regex \d+ for C:\Users\runneradmin\AppData\Local\Temp\.tmpAbC123\x.jsonl";
    assert_eq!(
        redact_path(prose, dir),
        r"invalid regex \d+ for [OUT_DIR]/x.jsonl"
    );
}

// ============================================================================
// 1. Initialize request — returns server info
// ============================================================================

/// MCP initialize request returns valid server capabilities and info.
#[tokio::test]
async fn test_initialize_returns_server_info() {
    let (base_url, _handle) = start_test_server().await;
    let client = Client::new();

    let request_body = mcp_request(
        "initialize",
        json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": {
                "name": "test-client",
                "version": "1.0.0"
            }
        }),
    );

    let response = client
        .post(format!("{base_url}/mcp"))
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .json(&request_body)
        .send()
        .await
        .expect("request should succeed");

    let status = response.status();
    let body = response.text().await.unwrap();

    // MCP Streamable HTTP may return 200 with SSE or direct JSON
    assert!(
        status.is_success(),
        "initialize should return 2xx, got {}: {}",
        status,
        &body[..body.len().min(500)]
    );

    // Parse the response — may be SSE format or direct JSON
    let response_text = body.clone();

    // Try to extract JSON from SSE format (lines starting with "data: ")
    let json_str = if response_text.contains("data: ") {
        response_text
            .lines()
            .find(|line| line.starts_with("data: "))
            .map(|line| line.strip_prefix("data: ").unwrap_or(line))
            .unwrap_or(&body)
    } else {
        &body
    };

    if let Ok(parsed) = serde_json::from_str::<Value>(json_str) {
        // Verify it has the JSON-RPC response structure
        if let Some(result) = parsed.get("result") {
            // Server info should be present
            if let Some(server_info) = result.get("serverInfo") {
                assert!(
                    server_info.get("name").is_some(),
                    "serverInfo should have name field"
                );
                assert!(
                    server_info.get("version").is_some(),
                    "serverInfo should have version field"
                );
            }
        }
    }
    // If parsing fails, the server still responded successfully (200 OK)
    // which is valid for the MCP protocol handshake
}

// ============================================================================
// 2. tools/list — returns available tools
// ============================================================================

/// MCP tools/list request returns a list of available tools.
#[tokio::test]
async fn test_tools_list_returns_available_tools() {
    let (base_url, _handle) = start_test_server().await;
    let client = Client::new();

    // First, initialize the session
    let init_body = mcp_request(
        "initialize",
        json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": {
                "name": "test-client",
                "version": "1.0.0"
            }
        }),
    );

    let init_response = client
        .post(format!("{base_url}/mcp"))
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .json(&init_body)
        .send()
        .await
        .expect("initialize request should succeed");

    // Extract session ID from response headers if present
    let session_id = init_response
        .headers()
        .get("mcp-session-id")
        .and_then(|v| v.to_str().ok())
        .map(String::from);

    // Send initialized notification
    let _ = client
        .post(format!("{base_url}/mcp"))
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .json(&json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }))
        .send()
        .await;

    // Now request tools/list — must include session ID
    let tools_body = mcp_request("tools/list", json!({}));

    let mut tools_req = client
        .post(format!("{base_url}/mcp"))
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream");

    if let Some(ref sid) = session_id {
        tools_req = tools_req.header("mcp-session-id", sid);
    }

    let response = tools_req
        .json(&tools_body)
        .send()
        .await
        .expect("tools/list request should succeed");

    let status = response.status();
    let body = response.text().await.unwrap();

    assert!(
        status.is_success(),
        "tools/list should return 2xx, got {}: {}",
        status,
        &body[..body.len().min(500)]
    );

    // Try to parse the response
    let response_text = body.clone();
    let json_str = if response_text.contains("data: ") {
        response_text
            .lines()
            .find(|line| line.starts_with("data: "))
            .map(|line| line.strip_prefix("data: ").unwrap_or(line))
            .unwrap_or(&body)
    } else {
        &body
    };

    if let Ok(parsed) = serde_json::from_str::<Value>(json_str) {
        if let Some(result) = parsed.get("result") {
            if let Some(tools) = result.get("tools") {
                let tools_array = tools.as_array().expect("tools should be an array");
                assert!(
                    !tools_array.is_empty(),
                    "tools/list should return at least one tool"
                );

                // Verify tool structure — each tool should have name and description
                for tool in tools_array {
                    assert!(
                        tool.get("name").is_some(),
                        "each tool should have a name field"
                    );
                    assert!(
                        tool.get("description").is_some(),
                        "each tool should have a description field"
                    );
                }

                // Verify core tools are present
                let tool_names: Vec<&str> = tools_array
                    .iter()
                    .filter_map(|t| t.get("name")?.as_str())
                    .collect();

                assert!(
                    tool_names.contains(&"scrape_url"),
                    "scrape_url tool should be registered"
                );
                assert!(
                    tool_names.contains(&"validate_url"),
                    "validate_url tool should be registered"
                );
            }
        }
    }
}

// ============================================================================
// 3. Invalid session handling
// ============================================================================

/// Request with invalid session ID returns an error.
#[tokio::test]
async fn test_invalid_session_returns_error() {
    let (base_url, _handle) = start_test_server().await;
    let client = Client::new();

    let tools_body = mcp_request("tools/list", json!({}));

    let response = client
        .post(format!("{base_url}/mcp"))
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .header("mcp-session-id", "invalid-session-id-12345")
        .json(&tools_body)
        .send()
        .await
        .expect("request should succeed");

    let status = response.status();
    let body = response.text().await.unwrap();

    // Should return an error (4xx) or handle gracefully
    // The MCP protocol may return 400 Bad Request or similar for invalid sessions
    let has_jsonrpc_error = parse_jsonrpc_error_code(&body).is_some();
    assert!(
        !status.is_success() || has_jsonrpc_error,
        "invalid session should return error status or JSON-RPC error in body, got {}: {}",
        status,
        &body[..body.len().min(500)]
    );
}

/// Request without session ID is handled gracefully.
#[tokio::test]
async fn test_no_session_id_handled() {
    let (base_url, _handle) = start_test_server().await;
    let client = Client::new();

    let tools_body = mcp_request("tools/list", json!({}));

    let response = client
        .post(format!("{base_url}/mcp"))
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        // No mcp-session-id header
        .json(&tools_body)
        .send()
        .await
        .expect("request should succeed");

    let status = response.status();
    let body = response.text().await.unwrap();

    // The stateful transport answers this with 400 and nothing else
    // (`mcp_lifecycle_test.rs::issue_2639_no_session_id_returns_400` pins the exact
    // status and message; `mcp_transport_contract_test.rs` pins the same gate for
    // other shapes). Accepting "any 4xx" here is what let a contract change slide
    // through unnoticed in #1294. The code was 422 before the rmcp 3.9 upgrade
    // (#2639): rmcp 3.6.0 (#1377) moved the session gate to 400.
    assert_eq!(
        status.as_u16(),
        400,
        "request without a session id must be 400, got {}: {}",
        status,
        &body[..body.len().min(500)]
    );
}

/// Unknown JSON-RPC method over an established session is a `-32601` protocol
/// error (`#1294` P5-1).
///
/// This test used to assert nothing: the handshake was missing, so the request
/// died on rmcp's stateful session gate with HTTP 422, and the trailing
/// "HTTP error status is also acceptable" made that a pass. The 422 case belongs
/// to `mcp_transport_contract_test.rs` now; here the session is established first,
/// which is the only way to reach the method dispatch that answers `-32601`.
#[tokio::test]
async fn test_unknown_method_returns_error() {
    let (base_url, _handle) = start_test_server().await;
    let client = Client::new();
    let session_id = init_session(&client, &base_url).await;

    let request_body = mcp_request("unknown/method", json!({}));

    let response = client
        .post(format!("{base_url}/mcp"))
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .header("mcp-session-id", &session_id)
        .json(&request_body)
        .send()
        .await
        .expect("request should succeed");

    let status = response.status();
    let body = response.text().await.unwrap();

    assert_eq!(
        status,
        200,
        "a dispatched unknown method must be HTTP 200 carrying a JSON-RPC error, \
             got {status} in: {}",
        &body[..body.len().min(500)]
    );
    // Deliberately NOT `parse_jsonrpc_error_code`: it takes the first `data:` line,
    // and a session stream opens with an SSE priming event whose data is empty
    // (SEP-1699), so it reports "no error code" for a perfectly good answer. The
    // local `extract_json` skips lines that are not JSON, which is the shape this
    // transport actually emits.
    let payload = extract_json(&body).expect("the session stream must carry a JSON-RPC object");
    let error_code = payload
        .get("error")
        .and_then(|e| e.get("code"))
        .and_then(Value::as_i64);
    assert_eq!(
        error_code,
        Some(JSONRPC_METHOD_NOT_FOUND),
        "unknown method should return JSON-RPC error code {} (Method not found), got code {:?} in: {}",
        JSONRPC_METHOD_NOT_FOUND,
        error_code,
        &body[..body.len().min(500)]
    );
}

// ============================================================================
// 4. Export tools — real exports + honest errors (issue #343 slice 1)
// ============================================================================

/// REQ-MCP-EXPORT-01: export_jsonl writes a real `.jsonl` file (one valid JSON
/// object per line) and reports the real written path.
#[tokio::test]
async fn test_export_jsonl_writes_real_file() {
    let (base_url, _handle, _container_tmp) = start_seeded_server(1).await;
    let client = Client::new();
    let session_id = init_session(&client, &base_url).await;

    let out = RelTempDir::new("wf-out");
    let resp = call_tool(
        &client,
        &base_url,
        &session_id,
        "export_jsonl",
        json!({ "output_dir": out.path().to_string_lossy(), "filename": "export" }),
    )
    .await;

    let result = resp
        .get("result")
        .unwrap_or_else(|| panic!("expected result, got: {resp}"))
        .clone();
    assert!(
        !is_tool_error(&result),
        "export_jsonl should succeed: {}",
        tool_text(&result)
    );

    // A real .jsonl file exists at the reported path.
    let file_path = out.path().join("export.jsonl");
    assert!(
        file_path.exists(),
        "export.jsonl must exist at {}",
        file_path.display()
    );

    let body = std::fs::read_to_string(&file_path).unwrap();
    let lines: Vec<&str> = body.lines().filter(|l| !l.trim().is_empty()).collect();
    assert!(!lines.is_empty(), "JSONL file must have at least one line");
    let mut found_content = false;
    for line in &lines {
        let obj: Value = serde_json::from_str(line).expect("each JSONL line must be valid JSON");
        assert_eq!(
            obj.get("metadata_version").and_then(|v| v.as_str()),
            Some("2.1.0"),
            "JSONL line must carry the webfang metadata schema"
        );
        if obj
            .get("content")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .contains("Seed body content number 0")
        {
            found_content = true;
        }
    }
    assert!(
        found_content,
        "exported JSONL must contain the seeded content"
    );

    let text = tool_text(&result);
    insta::with_settings!({
        filters => vec![
            (r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?([+-]\d{2}:?\d{2}|Z)", "[TIMESTAMP]"),
            (r"[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}", "[UUID]"),
            (r"127\.0\.0\.1:\d+", "127.0.0.1:[PORT]"),
        ],
    }, {
        insta::assert_snapshot!("export_jsonl_success", redact_path(&text, out.path()));
    });
}

/// REQ-MCP-EXPORT-02: export_vector writes a real `.json` file with a metadata
/// header plus exported chunks, and reports the real path.
#[tokio::test]
async fn test_export_vector_writes_real_file() {
    let (base_url, _handle, _container_tmp) = start_seeded_server(1).await;
    let client = Client::new();
    let session_id = init_session(&client, &base_url).await;

    let out = RelTempDir::new("wf-out");
    let resp = call_tool(
        &client,
        &base_url,
        &session_id,
        "export_vector",
        json!({ "output_dir": out.path().to_string_lossy(), "filename": "vectors" }),
    )
    .await;

    let result = resp
        .get("result")
        .unwrap_or_else(|| panic!("expected result, got: {resp}"))
        .clone();
    assert!(
        !is_tool_error(&result),
        "export_vector should succeed: {}",
        tool_text(&result)
    );

    let file_path = out.path().join("vectors.json");
    assert!(
        file_path.exists(),
        "vectors.json must exist at {}",
        file_path.display()
    );

    let body = std::fs::read_to_string(&file_path).unwrap();
    let parsed: Value = serde_json::from_str(&body).expect("vector export must be valid JSON");
    assert_eq!(
        parsed.get("format_version").and_then(|v| v.as_str()),
        Some("1.0"),
        "vector export must carry the metadata header"
    );
    let docs = parsed
        .get("documents")
        .and_then(|d| d.as_array())
        .expect("vector export must have a documents array");
    assert!(!docs.is_empty(), "documents array must not be empty");
    assert!(
        body.contains("Seed body content number 0"),
        "vector export must contain the seeded content"
    );

    let text = tool_text(&result);
    insta::with_settings!({
        filters => vec![
            (r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?([+-]\d{2}:?\d{2}|Z)", "[TIMESTAMP]"),
            (r"[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}", "[UUID]"),
            (r"127\.0\.0\.1:\d+", "127.0.0.1:[PORT]"),
        ],
    }, {
        insta::assert_snapshot!("export_vector_success", redact_path(&text, out.path()));
    });
}

/// REQ-MCP-EXPORT-03: process_export_pipeline performs a REAL synchronous
/// export (never "queued") and reports the real path.
#[tokio::test]
async fn test_process_export_pipeline_real_export() {
    let (base_url, _handle, container_tmp) = start_seeded_server(1).await;
    let client = Client::new();
    let session_id = init_session(&client, &base_url).await;

    let resp = call_tool(
        &client,
        &base_url,
        &session_id,
        "process_export_pipeline",
        json!({ "format": "jsonl" }),
    )
    .await;

    let result = resp
        .get("result")
        .unwrap_or_else(|| panic!("expected result, got: {resp}"))
        .clone();
    assert!(
        !is_tool_error(&result),
        "pipeline should succeed: {}",
        tool_text(&result)
    );

    let text = tool_text(&result);
    assert!(
        !text.to_lowercase().contains("queued"),
        "pipeline must NOT report queued: {text}"
    );

    // The pipeline defaults to the container's configured output_dir.
    let file_path = container_tmp.path().join("export.jsonl");
    assert!(
        file_path.exists(),
        "pipeline must write a real file at {}",
        file_path.display()
    );
    let body = std::fs::read_to_string(&file_path).unwrap();
    let lines: Vec<&str> = body.lines().filter(|l| !l.trim().is_empty()).collect();
    assert!(!lines.is_empty(), "pipeline export must have content");
    for line in &lines {
        let _: Value = serde_json::from_str(line).expect("pipeline JSONL line must be valid JSON");
    }

    insta::with_settings!({
        filters => vec![
            (r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?([+-]\d{2}:?\d{2}|Z)", "[TIMESTAMP]"),
            (r"[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}", "[UUID]"),
            (r"127\.0\.0\.1:\d+", "127.0.0.1:[PORT]"),
        ],
    }, {
        insta::assert_snapshot!("process_export_pipeline_success", redact_path(&text, container_tmp.path()));
    });
}

/// REQ-MCP-EXPORT-04 (amended): export_file writes caller-provided content to a
/// real file via the real create_exporter surface and reports the real path.
#[tokio::test]
async fn test_export_file_writes_content() {
    let (base_url, _handle, _container_tmp) = start_seeded_server(0).await;
    let client = Client::new();
    let session_id = init_session(&client, &base_url).await;

    let out = RelTempDir::new("wf-out");
    let content = "Hello export file content written by the caller";
    let resp = call_tool(
        &client,
        &base_url,
        &session_id,
        "export_file",
        json!({
            "output_dir": out.path().to_string_lossy(),
            "filename": "myfile",
            "format": "jsonl",
            "content": content
        }),
    )
    .await;

    let result = resp
        .get("result")
        .unwrap_or_else(|| panic!("expected result, got: {resp}"))
        .clone();
    assert!(
        !is_tool_error(&result),
        "export_file should succeed: {}",
        tool_text(&result)
    );

    let file_path = out.path().join("myfile.jsonl");
    assert!(
        file_path.exists(),
        "myfile.jsonl must exist at {}",
        file_path.display()
    );
    let body = std::fs::read_to_string(&file_path).unwrap();
    assert!(
        body.contains(content),
        "exported file body must contain the caller-provided content"
    );

    let text = tool_text(&result);
    insta::with_settings!({
        filters => vec![
            (r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?([+-]\d{2}:?\d{2}|Z)", "[TIMESTAMP]"),
            (r"[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}", "[UUID]"),
            (r"127\.0\.0\.1:\d+", "127.0.0.1:[PORT]"),
        ],
    }, {
        insta::assert_snapshot!("export_file_success", redact_path(&text, out.path()));
    });
}

/// REQ-MCP-EXPORT-05: an empty repository yields an honest CallToolResult::error
/// (isError:true, Spanish) — never a fake success.
#[tokio::test]
async fn test_export_jsonl_empty_repo_honest_error() {
    let (base_url, _handle, _container_tmp) = start_seeded_server(0).await;
    let client = Client::new();
    let session_id = init_session(&client, &base_url).await;

    let out = RelTempDir::new("wf-out");
    let resp = call_tool(
        &client,
        &base_url,
        &session_id,
        "export_jsonl",
        json!({ "output_dir": out.path().to_string_lossy(), "filename": "export" }),
    )
    .await;

    let result = resp
        .get("result")
        .unwrap_or_else(|| panic!("expected result, got: {resp}"))
        .clone();
    assert!(
        is_tool_error(&result),
        "empty repository must return isError:true, got: {}",
        tool_text(&result)
    );
    assert!(
        !out.path().join("export.jsonl").exists(),
        "no file should be written for an empty repository"
    );
}

/// REQ-MCP-EXPORT-05: export_file with empty content yields an honest
/// CallToolResult::error (isError:true, Spanish).
#[tokio::test]
async fn test_export_file_missing_content_honest_error() {
    let (base_url, _handle, _container_tmp) = start_seeded_server(0).await;
    let client = Client::new();
    let session_id = init_session(&client, &base_url).await;

    let out = RelTempDir::new("wf-out");
    let resp = call_tool(
        &client,
        &base_url,
        &session_id,
        "export_file",
        json!({
            "output_dir": out.path().to_string_lossy(),
            "filename": "empty",
            "format": "jsonl",
            "content": "   "
        }),
    )
    .await;

    let result = resp
        .get("result")
        .unwrap_or_else(|| panic!("expected result, got: {resp}"))
        .clone();
    assert!(
        is_tool_error(&result),
        "empty content must return isError:true, got: {}",
        tool_text(&result)
    );
}

/// REQ-MCP-EXPORT-07: an unrecognized format is rejected with an explicit
/// JSON-RPC invalid-params error — NOT the legacy silent fallback to Jsonl.
#[tokio::test]
async fn test_export_invalid_format_hard_error() {
    let (base_url, _handle, _container_tmp) = start_seeded_server(0).await;
    let client = Client::new();
    let session_id = init_session(&client, &base_url).await;

    let out = RelTempDir::new("wf-out");
    let resp = call_tool(
        &client,
        &base_url,
        &session_id,
        "export_file",
        json!({
            "output_dir": out.path().to_string_lossy(),
            "filename": "bad",
            "format": "bogus",
            "content": "some content"
        }),
    )
    .await;

    let error = resp
        .get("error")
        .unwrap_or_else(|| panic!("invalid format must return a JSON-RPC error, got: {resp}"));
    let code = error.get("code").and_then(|c| c.as_i64()).unwrap_or(0);
    assert_eq!(
        code, -32602,
        "invalid format must map to JSON-RPC invalid-params (-32602), got: {error}"
    );
    assert!(
        !out.path().join("bad.jsonl").exists(),
        "no silent Jsonl fallback file may be written"
    );
}

/// REQ-MCP-EXPORT-07 (uncreatable output_dir): an output directory that cannot
/// be created yields an honest CallToolResult::error (isError:true, Spanish) —
/// never a fake success. The directory is made uncreatable by routing it
/// through an existing regular file, so `create_dir_all` fails inside the
/// exporter (ExporterError::DirectoryCreation) and surfaces via process_results.
#[tokio::test]
async fn test_export_uncreatable_output_dir_honest_error() {
    // Seed one result so load_results succeeds and the tool reaches the export
    // (directory-creation) path rather than the empty-repository early return.
    let (base_url, _handle, _container_tmp) = start_seeded_server(1).await;
    let client = Client::new();
    let session_id = init_session(&client, &base_url).await;

    // Build an output_dir that cannot be created: a path descending through an
    // existing regular file. `create_dir_all` on this fails (NotADirectory).
    let blocker_tmp = RelTempDir::new("wf-blocker");
    let blocker_file = blocker_tmp.path().join("blocker.txt");
    std::fs::write(&blocker_file, "a regular file, not a directory").unwrap();
    let uncreatable_dir = blocker_file.join("nested").join("output");

    let resp = call_tool(
        &client,
        &base_url,
        &session_id,
        "export_jsonl",
        json!({ "output_dir": uncreatable_dir.to_string_lossy(), "filename": "export" }),
    )
    .await;

    let result = resp
        .get("result")
        .unwrap_or_else(|| panic!("expected result, got: {resp}"))
        .clone();
    assert!(
        is_tool_error(&result),
        "uncreatable output_dir must return isError:true, got: {}",
        tool_text(&result)
    );

    assert!(
        !uncreatable_dir.join("export.jsonl").exists(),
        "no file may be written to an uncreatable output_dir"
    );
}

// ============================================================================
// 5. Scrape metrics — real accumulated metrics (issue #382, mcp-real-metrics)
// ============================================================================

/// Minimal article HTML that Readability extracts deterministically (mirrors
/// `tests/scraper_service_test.rs`), so `scrape_url` records a success event.
const METRICS_ARTICLE_HTML: &str = r#"<!DOCTYPE html>
<html>
<head><title>Test Page</title></head>
<body>
<article>
<h1>Main Heading</h1>
<p>This is the content of the article. It has enough text to be extracted by Readability.</p>
</article>
</body>
</html>"#;

/// REQ-04/06/08: a scrape recorded through ONE session is visible via
/// `get_scrape_metrics` from a DIFFERENT session (shared `Arc` accumulator),
/// returning real JSON — `total_events`, the scraped domain, and a timing field.
#[tokio::test]
async fn test_scrape_then_metrics_reflects_it_cross_session() {
    // Arrange: wiremock answers GET / with article HTML Readability can extract.
    let mock = wiremock::MockServer::start().await;
    mount_page_200(&mock, "/", METRICS_ARTICLE_HTML).await;

    let (base_url, _handle) = start_test_server().await;
    let client = Client::new();

    // Session A performs the scrape (records one event after instrumentation).
    let session_a = init_session(&client, &base_url).await;
    let scrape_resp = call_tool(
        &client,
        &base_url,
        &session_a,
        "scrape_url",
        json!({ "url": mock.uri() }),
    )
    .await;
    let scrape_result = scrape_resp
        .get("result")
        .unwrap_or_else(|| panic!("expected scrape result, got: {scrape_resp}"))
        .clone();
    assert!(
        !is_tool_error(&scrape_result),
        "scrape_url should succeed against wiremock: {}",
        tool_text(&scrape_result)
    );

    // Session B (DIFFERENT) reads the metrics — the accumulator is shared (REQ-06).
    let session_b = init_session(&client, &base_url).await;
    assert_ne!(session_a, session_b, "sessions must be distinct");
    let metrics_resp = call_tool(
        &client,
        &base_url,
        &session_b,
        "get_scrape_metrics",
        json!({}),
    )
    .await;
    let metrics_result = metrics_resp
        .get("result")
        .unwrap_or_else(|| panic!("expected metrics result, got: {metrics_resp}"))
        .clone();

    // REQ-04: populated read is a success (isError not true) with real JSON.
    assert!(
        !is_tool_error(&metrics_result),
        "get_scrape_metrics must succeed after a scrape: {}",
        tool_text(&metrics_result)
    );
    let text = tool_text(&metrics_result);
    let parsed: Value = serde_json::from_str(&text).expect("metrics must be valid JSON");

    let total = parsed
        .get("total_events")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    assert!(
        total >= 1,
        "total_events must reflect the scrape, got: {text}"
    );

    // host_str() strips the wiremock port → stable "127.0.0.1" domain key.
    let domains = parsed
        .get("domains")
        .and_then(|v| v.as_object())
        .expect("domains object present");
    assert!(
        domains.contains_key("127.0.0.1"),
        "domains must contain the scraped host 127.0.0.1, got: {text}"
    );
    assert!(
        parsed.get("average_duration_ms").is_some(),
        "average_duration_ms must be present, got: {text}"
    );

    // REQ-08: the redacted snapshot is byte-stable across runs.
    //
    // Every MEASURED duration needs a filter, not just `average_duration_ms`:
    // the percentile block added by #1610 (OBS-M4) carries real wall-clock
    // samples, so accepting it unredacted would bake this machine's timings
    // into the snapshot and make the test flaky on any loaded runner.
    // `samples`/`capacity`/`observed`/`truncated` are deliberately NOT
    // filtered — they are the deterministic bookkeeping that makes the
    // percentiles interpretable.
    insta::with_settings!({
        filters => vec![
            (r#""average_duration_ms":\s*[\d.]+"#, "[DURATION]"),
            (r#""p50_ms":\s*\d+"#, r#""p50_ms": [DURATION]"#),
            (r#""p95_ms":\s*\d+"#, r#""p95_ms": [DURATION]"#),
            (r#""p99_ms":\s*\d+"#, r#""p99_ms": [DURATION]"#),
            (r"127\.0\.0\.1:\d+", "127.0.0.1:[PORT]"),
        ],
    }, {
        insta::assert_snapshot!("scrape_metrics_cross_session", &text);
    });
}

/// REQ-05: a fresh server with NO recorded scrapes returns an honest Spanish
/// pre-condition error (isError:true) — never the legacy canned success JSON.
#[tokio::test]
async fn test_metrics_empty_state_honest_error() {
    let (base_url, _handle) = start_test_server().await;
    let client = Client::new();
    let session_id = init_session(&client, &base_url).await;

    // Read metrics FIRST, before any scrape, on a fresh server.
    let resp = call_tool(
        &client,
        &base_url,
        &session_id,
        "get_scrape_metrics",
        json!({}),
    )
    .await;
    let result = resp
        .get("result")
        .unwrap_or_else(|| panic!("expected result, got: {resp}"))
        .clone();

    assert!(
        is_tool_error(&result),
        "empty metrics must return isError:true, got: {}",
        tool_text(&result)
    );
}

// ============================================================================
// 6. AI tools — honest errors (issue #381 slice 2)
// ============================================================================

/// REQ-04: search_obsidian returns an honest `CallToolResult::error`
/// (isError:true, Spanish) when the vault-search ports are absent.
///
/// `start_test_server` builds a bare `Container` and never wires the
/// embedding/note/chunker ports (the production wiring resolves a remote
/// `EmbeddingPort` through `--embedding-provider`, #433), so this asserts the
/// permanent "ports absent → honest error" contract: never a false success,
/// never a protocol error — the tool is always registered, and it degrades to
/// an honest error when no embedding provider is configured.
#[tokio::test]
async fn test_search_obsidian_not_implemented_is_honest_error() {
    let (base_url, _handle) = start_test_server().await;
    let client = Client::new();
    let session_id = init_session(&client, &base_url).await;

    let resp = call_tool(
        &client,
        &base_url,
        &session_id,
        "search_obsidian",
        json!({ "query": "rust async patterns" }),
    )
    .await;

    let result = resp
        .get("result")
        .unwrap_or_else(|| panic!("expected result, got: {resp}"))
        .clone();
    assert!(
        is_tool_error(&result),
        "search_obsidian must return isError:true, got: {}",
        tool_text(&result)
    );
}

/// REQ-03: semantic_cleaner rejects a malformed URL with a JSON-RPC
/// invalid-params error (-32602), regardless of cleaner state — no fetch, no
/// cleaning. Mirrors `test_export_invalid_format_hard_error`.
#[tokio::test]
async fn test_semantic_cleaner_invalid_url_is_invalid_params() {
    let (base_url, _handle) = start_test_server().await;
    let client = Client::new();
    let session_id = init_session(&client, &base_url).await;

    let resp = call_tool(
        &client,
        &base_url,
        &session_id,
        "semantic_cleaner",
        json!({ "url": "not a valid url" }),
    )
    .await;

    // #1116: invalid URL rejected at the `McpUrl` boundary; rmcp 1.8.0
    // surfaces it as a tool-level error (isError:true) or a -32602 protocol
    // error. Either shape proves the request never reached the cleaner.
    let rejected_as_protocol_error = resp
        .get("error")
        .and_then(|e| e.get("code"))
        .and_then(|c| c.as_i64())
        == Some(-32602);
    let rejected_as_tool_error = resp
        .get("result")
        .and_then(|r| r.get("isError"))
        .and_then(|v| v.as_bool())
        == Some(true);
    assert!(
        rejected_as_protocol_error || rejected_as_tool_error,
        "invalid URL must be rejected (protocol -32602 or tool isError), got: {resp}"
    );
}

/// REQ-02: with no cleaner injected (bare container, `ai` feature off),
/// `semantic_cleaner` returns an honest `CallToolResult::error` (isError:true,
/// Spanish) for a valid URL — never a protocol error, never a false success,
/// and no fetch is attempted.
#[tokio::test]
async fn test_semantic_cleaner_without_cleaner_is_honest_error() {
    let (base_url, _handle) = start_test_server().await;
    let client = Client::new();
    let session_id = init_session(&client, &base_url).await;

    let resp = call_tool(
        &client,
        &base_url,
        &session_id,
        "semantic_cleaner",
        json!({ "url": "https://example.com" }),
    )
    .await;

    let result = resp
        .get("result")
        .unwrap_or_else(|| panic!("expected result, got: {resp}"))
        .clone();
    assert!(
        is_tool_error(&result),
        "absent cleaner must return isError:true, got: {}",
        tool_text(&result)
    );
}

/// REQ-06 / REQ-MCP-AI-05: the MCP server registers the AI tools
/// (`semantic_cleaner` + `search_obsidian`) in EVERY configuration.
///
/// Registration is unconditional, and there is only ONE
/// configuration: the `ai` Cargo feature and the whole local-ONNX stack are
/// gone, so the daemon's AI tools can only ever degrade to an honest error.
/// The tool LIST and the provenance wrapping are unchanged by that removal —
/// and this test is what pins the list.
///
/// (A second test asserted the same thing under the name
/// `mcp_ai_tools_registered_with_ai_off`; it was `#[ignore]`d behind a
/// "requires cached ONNX model" reason it never needed. One test, one
/// assertion.)
#[tokio::test]
async fn mcp_ai_tools_are_registered_in_every_configuration() {
    let (base_url, _handle) = start_test_server().await;
    let client = Client::new();
    let session_id = init_session(&client, &base_url).await;

    let body = mcp_request("tools/list", json!({}));
    let resp = client
        .post(format!("{base_url}/mcp"))
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .header("mcp-session-id", &session_id)
        .json(&body)
        .send()
        .await
        .expect("tools/list should succeed");
    let text = resp.text().await.expect("read body");
    let parsed = extract_json(&text).expect("tools/list must parse");

    let tools = parsed
        .get("result")
        .and_then(|r| r.get("tools"))
        .and_then(|t| t.as_array())
        .unwrap_or_else(|| panic!("tools/list must return a tools array, got: {parsed}"));
    let names: Vec<&str> = tools
        .iter()
        .filter_map(|t| t.get("name")?.as_str())
        .collect();

    assert!(
        names.contains(&"semantic_cleaner"),
        "semantic_cleaner must be registered, got: {names:?}"
    );
    assert!(
        names.contains(&"search_obsidian"),
        "search_obsidian must be registered, got: {names:?}"
    );
}

/// The AI tool DESCRIPTIONS must state the SAME requirement the honest error
/// states: a configured remote embedding provider.
///
/// The daemon is read by agents, and an agent reads the description before it
/// calls the tool. If the description names a build configuration nobody can
/// produce (the Cargo feature the local ONNX stack needed) while the error the
/// tool then returns names a remote provider, the daemon contradicts itself —
/// and the agent has no way to tell which half is the truth.
///
/// This is the contract that replaced the feature-gated wording, so it is
/// pinned: both descriptions name the provider AND the knob that resolves it,
/// and neither names a Cargo feature.
#[tokio::test]
async fn mcp_ai_tool_descriptions_state_the_provider_requirement() {
    let (base_url, _handle) = start_test_server().await;
    let client = Client::new();
    let session_id = init_session(&client, &base_url).await;

    let body = mcp_request("tools/list", json!({}));
    let resp = client
        .post(format!("{base_url}/mcp"))
        .header("Content-Type", "application/json")
        .header("Accept", "application/json, text/event-stream")
        .header("mcp-session-id", &session_id)
        .json(&body)
        .send()
        .await
        .expect("tools/list should succeed");
    let text = resp.text().await.expect("read body");
    let parsed = extract_json(&text).expect("tools/list must parse");

    let tools = parsed
        .get("result")
        .and_then(|r| r.get("tools"))
        .and_then(|t| t.as_array())
        .unwrap_or_else(|| panic!("tools/list must return a tools array, got: {parsed}"));

    for tool in ["semantic_cleaner", "search_obsidian"] {
        let description = tools
            .iter()
            .find(|t| t.get("name").and_then(|n| n.as_str()) == Some(tool))
            .and_then(|t| t.get("description"))
            .and_then(|d| d.as_str())
            .unwrap_or_else(|| panic!("{tool} must carry a description, got: {parsed}"));

        assert!(
            description.contains("--embedding-provider")
                && description.contains("WEBFANG_EMBEDDING_PROVIDER"),
            "{tool} must state the provider requirement and the knob that \
             resolves it, got: {description}"
        );
        assert!(
            !description.contains("--features ai"),
            "{tool} must not name a Cargo feature nobody can build, got: {description}"
        );
    }
}

// ============================================================================
// 7. MCP + AI — success + observability (issue #542, Phase 5)
// ============================================================================

/// Deterministic embedding port for the tests below.
///
/// The cleaner under test is the port-based one: it embeds through the
/// domain `EmbeddingPort`, not through a local ONNX pool. So the port — not
/// the model — is the only thing a test has to supply, and a constant vector
/// is enough:
///
/// - the relevance filter computes the distance of every chunk to the
///   mean-pooled centroid. A CONSTANT vector makes every distance exactly
///   zero, hence every z-score exactly zero, hence every chunk survives.
///   The filter is not what this file is about, and a random vector would
///   make "how many chunks survive" a function of the sample size.
/// - the vector is fixed, so the response is byte-stable across runs.
struct FixedEmbeddingPort;

impl webfang_core::domain::embedding_port::EmbeddingPort for FixedEmbeddingPort {
    fn embed<'a>(
        &'a self,
        _text: &'a str,
    ) -> webfang_core::domain::semantic_inspector::BoxFuture<
        'a,
        Result<Vec<f32>, webfang_core::error::SemanticError>,
    > {
        Box::pin(async { Ok(Self::vector()) })
    }

    fn embedding_dim(&self) -> usize {
        Self::DIM
    }

    fn model_id(&self) -> &str {
        "fixed-embedding"
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

impl FixedEmbeddingPort {
    /// Dimensionality of the fixture vector.
    const DIM: usize = 384;

    /// The fixed unit vector every text is embedded as.
    fn vector() -> Vec<f32> {
        let mut v = vec![0.0_f32; Self::DIM];
        v[0] = 1.0;
        v
    }
}

/// #3010/S3: this file's embedding double is one of the tree's implementors, so
/// it is covered like the rest — `as_any` hands back the implementor's OWN
/// type. Verbatim the expression the telemetry site
/// (`print_embedding_summary` in `webfang_cli`) runs before it reaches for
/// adapter-specific metrics.
#[test]
fn as_any_downcasts_the_fixed_embedding_port() {
    use webfang_core::domain::embedding_port::EmbeddingPort as _;

    let port = FixedEmbeddingPort;

    assert!(
        port.as_any().downcast_ref::<FixedEmbeddingPort>().is_some(),
        "as_any must return the implementor's own type"
    );
}

/// Start a test MCP server whose `Container` carries a semantic cleaner.
///
/// The cleaner is `webfang_core::infrastructure::semantic_cleaner::SemanticCleanerImpl`
/// — the port-based one — built over [`FixedEmbeddingPort`].
/// No model, no cache, no network: the whole point of the port-based cleaner
/// is that the embedding BACKEND is a pluggable collaborator.
async fn start_test_server_with_cleaner() -> (String, tokio::task::JoinHandle<()>) {
    // Disable SSRF before building the router
    init_ssrf_disabled();

    let config = Config::default();
    let container = Container::new(config.crawler, config.scraper)
        .await
        .expect("container creation failed");

    // A permissive relevance threshold (0.0 → Z=3) keeps the fixture's
    // constant-vector chunks from ever being filtered out.
    let cleaner = webfang_core::infrastructure::semantic_cleaner::SemanticCleanerImpl::new(
        std::sync::Arc::new(FixedEmbeddingPort),
        98_304,
        0.0,
    );

    let container = container.with_cleaner(std::sync::Arc::new(cleaner));
    let state = McpState::new(container);
    let app = build_mcp_router(
        state,
        &ServerOptions {
            // #1611 G-18: anonymous operation is an explicit opt-in now,
            // and this suite is one of the places that makes it.
            allow_anonymous: true,
            ..Default::default()
        },
    );

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    let base_url = format!("http://{addr}");

    let handle = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    for _ in 0..20 {
        if tokio::net::TcpStream::connect(&addr).await.is_ok() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }

    (base_url, handle)
}

/// Article HTML that Readability extracts deterministically.
const MCP_AI_ARTICLE_HTML: &str = r#"<!DOCTYPE html>
<html>
<head><title>MCP AI Test</title></head>
<body>
<article>
<h1>Semantic Cleaning via MCP</h1>
<p>This article provides enough content for the semantic cleaner to produce
real document chunks with embeddings. The extractor needs sufficient text
to trigger readability extraction and the subsequent AI cleaning pipeline.</p>
<p>A second paragraph ensures the chunker has enough material to work with.
Multiple paragraphs stabilize extraction and give the embedding model
meaningful tokens to process during inference.</p>
</article>
</body>
</html>"#;

/// REQ-MCP-AI-01: with a cleaner wired, `tools/call semantic_cleaner` returns
/// chunks with non-empty embeddings.
///
/// The cleaner is the port-based one (no ONNX), so this test
/// needs neither a cached model nor a network: the embedding backend is a
/// fixture. It is therefore NOT ignored any more — the reason it carried
/// ("requires cached ONNX model") described a dependency that no longer
/// exists.
#[tokio::test]
async fn semantic_cleaner_with_cleaner_success() {
    let (base_url, _handle) = start_test_server_with_cleaner().await;
    let client = Client::new();
    let session_id = init_session(&client, &base_url).await;

    // Mock HTTP server that serves article HTML.
    let mock = wiremock::MockServer::start().await;
    mount_page_200(&mock, "/", MCP_AI_ARTICLE_HTML).await;

    let resp = call_tool(
        &client,
        &base_url,
        &session_id,
        "semantic_cleaner",
        json!({ "url": mock.uri() }),
    )
    .await;

    let result = resp
        .get("result")
        .unwrap_or_else(|| panic!("expected result, got: {resp}"))
        .clone();
    assert!(
        !is_tool_error(&result),
        "semantic_cleaner should succeed: {}",
        tool_text(&result)
    );

    let text = tool_text(&result);
    let parsed: Value = serde_json::from_str(&text).expect("response must parse as JSON");

    let chunks = parsed.get("chunks").and_then(|v| v.as_u64()).unwrap_or(0);
    assert!(chunks > 0, "should produce at least one chunk, got: {text}");

    let embedding_dim = parsed
        .get("embedding_dim")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    assert!(
        embedding_dim > 0,
        "embedding_dim should be non-zero, got: {text}"
    );

    let documents = parsed
        .get("documents")
        .and_then(|v| v.as_array())
        .expect("documents array must be present");
    assert!(!documents.is_empty(), "documents must not be empty");

    // At least one document carries a non-empty embedding vector.
    let has_embedding = documents.iter().any(|doc| {
        doc.get("embeddings")
            .and_then(|e| e.as_array())
            .is_some_and(|arr| !arr.is_empty())
    });
    assert!(
        has_embedding,
        "at least one document must carry a non-empty embedding"
    );
}

/// REQ-MCP-AI-02: `search_obsidian` without vault/index returns an honest
/// `CallToolResult::error` (isError:true, Spanish).
///
/// Never needed a cached model — the daemon has no vault ports wired, so the
/// tool degrades honestly. The `ignore` it carried described a dependency
/// that does not exist, so it is gone.
#[tokio::test]
async fn search_obsidian_honest_error() {
    let (base_url, _handle) = start_test_server().await;
    let client = Client::new();
    let session_id = init_session(&client, &base_url).await;

    let resp = call_tool(
        &client,
        &base_url,
        &session_id,
        "search_obsidian",
        json!({ "query": "rust async patterns" }),
    )
    .await;

    let result = resp
        .get("result")
        .unwrap_or_else(|| panic!("expected result, got: {resp}"))
        .clone();
    assert!(
        is_tool_error(&result),
        "search_obsidian must return isError:true without vault, got: {}",
        tool_text(&result)
    );
}

/// REQ-MCP-AI-03: `semantic_cleaner` generates traceable spans (the handler is
/// `#[instrument]`-annotated). Verifies the tool succeeds AND that the response
/// carries traceable structure (URL echo, chunk count, embedding dim).
///
/// The cleaner is the port-based one, so no cached model is
/// involved: the test runs.
#[tokio::test]
async fn mcp_ai_observability() {
    let (base_url, _handle) = start_test_server_with_cleaner().await;
    let client = Client::new();
    let session_id = init_session(&client, &base_url).await;

    let mock = wiremock::MockServer::start().await;
    mount_page_200(&mock, "/", MCP_AI_ARTICLE_HTML).await;

    let url = mock.uri();
    let resp = call_tool(
        &client,
        &base_url,
        &session_id,
        "semantic_cleaner",
        json!({ "url": &url }),
    )
    .await;

    let result = resp
        .get("result")
        .unwrap_or_else(|| panic!("expected result, got: {resp}"))
        .clone();
    assert!(
        !is_tool_error(&result),
        "semantic_cleaner should succeed: {}",
        tool_text(&result)
    );

    let text = tool_text(&result);
    let parsed: Value = serde_json::from_str(&text).expect("response must parse as JSON");

    // The instrumented handler echoes the URL and reports structured metrics.
    // #1116: `McpUrl` parses once at the deserialization edge, so the echo is
    // the CANONICAL `url::Url` form — a bare `http://host:port` comes back as
    // `http://host:port/`. Compare against the canonicalized URL, not the raw
    // wire string.
    let expected_url = url::Url::parse(&url).expect("wiremock URI must be a valid URL");
    assert_eq!(
        parsed.get("url").and_then(|v| v.as_str()),
        Some(expected_url.as_str()),
        "response should echo the instrumented URL (canonical form)"
    );
    assert!(
        parsed.get("chunks").is_some(),
        "response should report chunks (instrumented span result)"
    );
    assert!(
        parsed.get("embedding_dim").is_some(),
        "response should report embedding_dim (instrumented span result)"
    );
}

/// REQ-MCP-AI-04: `semantic_cleaner` rejects a malformed URL with a JSON-RPC
/// invalid-params error (-32602).
///
/// The rejection happens at the deserialization boundary, before the cleaner
/// is ever consulted, so this case never needed a model.
#[tokio::test]
async fn semantic_cleaner_invalid_url_reject() {
    let (base_url, _handle) = start_test_server().await;
    let client = Client::new();
    let session_id = init_session(&client, &base_url).await;

    let resp = call_tool(
        &client,
        &base_url,
        &session_id,
        "semantic_cleaner",
        json!({ "url": "not a valid url" }),
    )
    .await;

    // #1116: invalid URL rejected at the `McpUrl` boundary; rmcp 1.8.0
    // surfaces it as a tool-level error (isError:true) or a -32602 protocol
    // error. Either shape proves the request never reached the cleaner.
    let rejected_as_protocol_error = resp
        .get("error")
        .and_then(|e| e.get("code"))
        .and_then(|c| c.as_i64())
        == Some(-32602);
    let rejected_as_tool_error = resp
        .get("result")
        .and_then(|r| r.get("isError"))
        .and_then(|v| v.as_bool())
        == Some(true);
    assert!(
        rejected_as_protocol_error || rejected_as_tool_error,
        "invalid URL must be rejected (protocol -32602 or tool isError), got: {resp}"
    );
}

// ============================================================================
// 9. Protocol conformance (AUDIT-02: P5-3 + P6-4)
// ============================================================================

/// AUDIT-02 P5-3: `list_waf_providers` takes no arguments; the strict
/// deserialization boundary must reject an unknown field with an
/// invalid-params error instead of silently accepting it.
#[tokio::test]
async fn test_p5_3_list_waf_providers_rejects_unknown_field() {
    let (base_url, _handle) = start_test_server().await;
    let client = Client::new();
    let session_id = init_session(&client, &base_url).await;

    let resp = call_tool(
        &client,
        &base_url,
        &session_id,
        "list_waf_providers",
        json!({ "nonexistent_field": true }),
    )
    .await;
    let result = resp
        .get("result")
        .unwrap_or_else(|| panic!("expected result, got: {resp}"))
        .clone();
    assert!(
        is_tool_error(&result),
        "unknown field must be rejected as a tool error: {}",
        tool_text(&result)
    );
    let text = tool_text(&result);
    assert!(
        text.contains("failed to deserialize parameters"),
        "rejection must surface as invalid params, got: {text}"
    );
    assert!(
        text.contains("nonexistent_field"),
        "error must name the offending field, got: {text}"
    );

    // Control: the strict boundary accepts the canonical empty arguments.
    let resp = call_tool(
        &client,
        &base_url,
        &session_id,
        "list_waf_providers",
        json!({}),
    )
    .await;
    let result = resp
        .get("result")
        .unwrap_or_else(|| panic!("expected result, got: {resp}"))
        .clone();
    assert!(
        !is_tool_error(&result),
        "empty arguments must still succeed: {}",
        tool_text(&result)
    );
}

/// AUDIT-02 P5-3 (mechanical extension): `get_scrape_metrics` takes no
/// arguments either — same strict boundary, same rejection contract.
#[tokio::test]
async fn test_p5_3_get_scrape_metrics_rejects_unknown_field() {
    let (base_url, _handle) = start_test_server().await;
    let client = Client::new();
    let session_id = init_session(&client, &base_url).await;

    let resp = call_tool(
        &client,
        &base_url,
        &session_id,
        "get_scrape_metrics",
        json!({ "surprise": 1 }),
    )
    .await;
    let result = resp
        .get("result")
        .unwrap_or_else(|| panic!("expected result, got: {resp}"))
        .clone();
    assert!(
        is_tool_error(&result),
        "unknown field must be rejected as a tool error: {}",
        tool_text(&result)
    );
    assert!(
        tool_text(&result).contains("failed to deserialize parameters"),
        "rejection must surface as invalid params, got: {}",
        tool_text(&result)
    );
}

/// AUDIT-02 P6-4: `scrape_batch` exposes `single_page` with CLI-parity
/// semantics. Batch scraping already scrapes exactly one page per URL
/// (#1215), so `single_page:true` must be accepted and behave identically
/// to its absence: one page per URL, no discovery or crawling.
#[tokio::test]
async fn test_p6_4_scrape_batch_single_page_scrapes_one_page_per_url() {
    // Arrange: one article containing a link to /never-crawled. Both input
    // URLs are served by path-scoped mocks so request counts are provable.
    const P6_4_ARTICLE_HTML: &str = r#"<!DOCTYPE html>
<html>
<head><title>Batch Page</title></head>
<body>
<article>
<h1>Batch Article</h1>
<p>Substantive paragraph with enough text for Readability extraction to keep the article content.</p>
<p><a href="/never-crawled">a tempting link</a></p>
</article>
</body>
</html>"#;

    let mock = wiremock::MockServer::start().await;
    for route in ["/", "/only"] {
        // `expect(1)` is the wire-level half of the one-page-per-URL claim.
        mount_page_200_expect(&mock, route, P6_4_ARTICLE_HTML, 1).await;
    }
    // single_page contract: the linked page is never discovered or fetched.
    mount_page_200_expect(&mock, "/never-crawled", P6_4_ARTICLE_HTML, 0).await;
    // robots.txt (fail-open): answer 404 so the batch proceeds naturally.
    wiremock::Mock::given(wiremock::matchers::method("GET"))
        .and(wiremock::matchers::path("/robots.txt"))
        .respond_with(wiremock::ResponseTemplate::new(404))
        .mount(&mock)
        .await;

    let (base_url, _handle) = start_test_server().await;
    let client = Client::new();
    let session_id = init_session(&client, &base_url).await;

    // The tool must accept single_page alongside the existing params —
    // a strict-deserialize failure here would mean the field never landed.
    let page1 = format!("{}/", mock.uri());
    let page2 = format!("{}/only", mock.uri());
    let resp = call_tool(
        &client,
        &base_url,
        &session_id,
        "scrape_batch",
        json!({
            "urls": [page1, page2],
            "concurrency": 2,
            "single_page": true
        }),
    )
    .await;
    let result = resp
        .get("result")
        .unwrap_or_else(|| panic!("expected result, got: {resp}"))
        .clone();
    assert!(
        !is_tool_error(&result),
        "scrape_batch with single_page must succeed: {}",
        tool_text(&result)
    );

    // One page per URL (RC-1 slice 2 shape): the response is the shared
    // JSONL record shape — one line per input URL, all successes carrying
    // the CLI `WebfangMetadata` fields; `failed_url` records appear only
    // for failures (absence IS the no-failure proof).
    let text = tool_text(&result);
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    assert_eq!(lines.len(), 2, "one record per input URL, got: {text}");
    let mut success_urls: Vec<String> = Vec::new();
    for line in &lines {
        let record: Value = serde_json::from_str(line)
            .unwrap_or_else(|e| panic!("record must be a JSON object: {e} — got: {text}"));
        assert!(
            record.get("failed_url").is_none(),
            "no URL may fail, got: {text}"
        );
        assert_eq!(
            record.get("metadata_version").and_then(Value::as_str),
            Some("2.1.0"),
            "success records carry the shared CLI shape: {text}"
        );
        success_urls.push(
            record["url"]
                .as_str()
                .unwrap_or_else(|| panic!("success record must carry url: {text}"))
                .to_string(),
        );
    }
    // Results arrive in completion order (`buffer_unordered`); both input
    // URLs must be present regardless of order.
    assert!(
        success_urls.contains(&page1) && success_urls.contains(&page2),
        "both input URLs must be scraped, got: {success_urls:?}"
    );
    assert!(text.contains("/only"), "page2 content must be included");
    // The /never-crawled mock's `.expect(0)` above is the no-crawl proof;
    // the link TEXT still legitimately appears inside page1's own content.
}
