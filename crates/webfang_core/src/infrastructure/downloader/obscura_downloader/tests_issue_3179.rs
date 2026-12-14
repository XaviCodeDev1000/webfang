//! End-to-end proof of #3179: the browser backend refuses private targets by
//! range, and only the declared relaxation changes that decision.
//!
//! The assertions read the child's exit code and the emitted trace event,
//! **never an HTTP status**: a rendered `obscura fetch` reports no HTTP status
//! in any version, and the only status Layer 2 can produce is the synthesized
//! one in `build_page`. Reaching `Ok` here would mean that synthesized status
//! leaked through, which is exactly what these tests refuse to accept.
//!
//! Gated on `WEBFANG_OBSCURA_E2E_BIN`, which the required `obscura-hybrid` CI
//! job points at the pinned binary. Without it the tests skip with a printed
//! reason — never a silent pass, because a skip is not evidence.

// The whole module is Unix-only: these tests spawn child processes and serve a
// loopback fixture. Gating the module instead of each item keeps the imports
// from compiling — and failing `-D warnings` as unused — on the Windows
// cross-lint job, which is the only target where none of this is reachable.
#![cfg(unix)]

use std::io::Write;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use url::Url;

use super::private_network::ALLOW_PRIVATE_NETWORK_VAR;
use super::{DownloadError, Downloader, ObscuraDownloader};
use crate::infrastructure::observability::test_log_capture::LogBuffer;

/// How long one E2E fetch may take before the test fails loudly. A range
/// refusal is decided before the socket, so a real fetch is fast; a hang here
/// means obscura changed behavior, not that the test should wait.
const E2E_TIMEOUT_SECS: u64 = 10;

/// Markers the local fixture serves, so the positive control proves a page
/// actually rendered instead of merely exiting zero.
const FIXTURE_MARKER: &str = "obscura-e2e-fixture";

/// Targets Obscura must refuse while its private-network guard is on.
///
/// These ranges already exist in `domain::ssrf_guard::classification`; the
/// range *deltas* of #3179 belong to the other lane, so nothing here depends
/// on them.
const REFUSED_TARGETS: [&str; 3] = [
    "http://10.0.0.1/",                         // RFC1918
    "http://169.254.169.254/latest/meta-data/", // link-local / cloud metadata
    "http://[::1]/",                            // IPv6 loopback
];

fn e2e_binary() -> Option<PathBuf> {
    match std::env::var_os("WEBFANG_OBSCURA_E2E_BIN") {
        Some(path) if !path.is_empty() => Some(PathBuf::from(path)),
        _ => {
            eprintln!("skipping: set WEBFANG_OBSCURA_E2E_BIN to a real obscura binary");
            None
        },
    }
}

/// One child run, reduced to what the assertions read.
struct ChildRun {
    success: bool,
    stdout: String,
    stderr: String,
}

/// Run `obscura fetch --dump html <url>` with the declaration either set or
/// explicitly absent, so the two runs differ in nothing else.
async fn run_obscura(binary: &Path, url: &Url, declaration: Option<&str>) -> ChildRun {
    let mut command = tokio::process::Command::new(binary);
    command
        .args(["fetch", "--dump", "html", url.as_str()])
        .stdin(Stdio::null())
        .kill_on_drop(true);
    match declaration {
        Some(value) => {
            command.env(ALLOW_PRIVATE_NETWORK_VAR, value);
        },
        None => {
            command.env_remove(ALLOW_PRIVATE_NETWORK_VAR);
        },
    }
    let output = tokio::time::timeout(Duration::from_secs(E2E_TIMEOUT_SECS), command.output())
        .await
        .expect("obscura must answer before the E2E timeout")
        .expect("obscura must spawn");
    ChildRun {
        success: output.status.success(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

/// Minimal loopback HTTP fixture. Lives in its own thread so it works under the
/// current-thread test runtime; it serves until the deadline or three
/// connections, then exits on its own.
struct LoopbackFixture {
    port: u16,
}

impl LoopbackFixture {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback fixture");
        let port = listener.local_addr().expect("fixture address").port();
        listener
            .set_nonblocking(true)
            .expect("fixture listener nonblocking");
        std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(E2E_TIMEOUT_SECS);
            let body = format!("<html><body>{FIXTURE_MARKER}</body></html>");
            while Instant::now() < deadline {
                match listener.accept() {
                    Ok((mut socket, _)) => {
                        let response = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        );
                        let _ = socket.write_all(response.as_bytes());
                        let _ = socket.flush();
                    },
                    Err(ref error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(25));
                    },
                    Err(_) => break,
                }
            }
        });
        Self { port }
    }

    fn url(&self) -> Url {
        Url::parse(&format!("http://127.0.0.1:{}/index.html", self.port)).expect("fixture URL")
    }
}

/// Criterion 1: each private target is refused, and the refusal is visible in
/// the exit code and the trace instead of in an HTTP status.
#[cfg_attr(miri, ignore)]
#[tokio::test]
async fn issue_3179_private_targets_are_refused_by_range_not_by_status() {
    let Some(binary) = e2e_binary() else { return };
    if std::env::var_os(ALLOW_PRIVATE_NETWORK_VAR).is_some() {
        eprintln!(
            "skipping: {ALLOW_PRIVATE_NETWORK_VAR} is exported here, so the guard is relaxed"
        );
        return;
    }

    for raw in REFUSED_TARGETS {
        let url = Url::parse(raw).expect("static target URL");
        let downloader = ObscuraDownloader::new(E2E_TIMEOUT_SECS, &binary);

        let (buffer, guard) = LogBuffer::capture();
        let outcome = downloader.fetch(&url).await;
        let captured = buffer.text();
        drop(guard);

        let error = match outcome {
            Ok(page) => panic!(
                "{raw} produced a page with status {} — the browser backend must refuse it by \
                 range, and any page at all means the synthesized Layer 2 status leaked through",
                page.status
            ),
            Err(error) => error,
        };
        let DownloadError::Internal(message) = error else {
            panic!("{raw}: expected the non-zero child exit to surface as Internal, got {error:?}");
        };
        assert!(
            message.starts_with("obscura exited with"),
            "{raw}: the refusal must name the child exit, got: {message}"
        );
        assert!(
            !message.contains("exit status: 0"),
            "{raw}: a refusal cannot come from a successful child, got: {message}"
        );

        assert!(
            captured.contains("browser_exit"),
            "{raw}: the trace must record the child exit, captured: {captured}"
        );
        let exit_line = captured
            .lines()
            .find(|line| line.contains("browser_exit"))
            .expect("browser_exit line");
        assert!(
            exit_line.contains("success=false"),
            "{raw}: the recorded exit must be a failure, got: {exit_line}"
        );
        assert!(
            exit_line.contains("layer=2"),
            "{raw}: the failure must be attributed to the browser backend, got: {exit_line}"
        );
    }
}

/// Criterion 1, positive control: the same binary renders the same loopback URL
/// once the relaxation is declared. The refusal above is therefore Obscura's
/// policy decision, not a dead binary or a broken spawn.
#[cfg_attr(miri, ignore)]
#[tokio::test]
async fn issue_3179_loopback_refusal_is_policy_not_a_broken_spawn() {
    let Some(binary) = e2e_binary() else { return };
    let fixture = LoopbackFixture::start();
    let url = fixture.url();

    let refused = run_obscura(&binary, &url, None).await;
    assert!(
        !refused.success,
        "loopback must be refused while the guard is on, got stdout={:?} stderr={:?}",
        refused.stdout, refused.stderr
    );

    let allowed = run_obscura(&binary, &url, Some("1")).await;
    assert!(
        allowed.success,
        "{ALLOW_PRIVATE_NETWORK_VAR}=1 must let loopback render, got stderr={:?}",
        allowed.stderr
    );
    assert!(
        allowed.stdout.contains(FIXTURE_MARKER),
        "the relaxed run must return the fixture body, got: {:?}",
        allowed.stdout
    );
}
