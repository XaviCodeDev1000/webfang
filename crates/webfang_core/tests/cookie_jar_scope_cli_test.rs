#![cfg_attr(
    test,
    allow(clippy::unwrap_used, clippy::expect_used, clippy::disallowed_methods)
)]

//! `--cookie-jar-scope` reaches the CLI run (#3161): the scope an operator names
//! is the scope the run serves from.
//!
//! Every case drives the REAL binary (`webfang_path()` through the sanitized
//! harness command, `cli_harness::std_cmd`) against an ephemeral wiremock site,
//! and reads the SERVER's own observation of the `Cookie` header each arrival
//! carried — never the client's opinion of itself.
//!
//! The site is chosen so both scope answers are visible on the wire:
//!
//! - `/seed` answers `Set-Cookie: probe=1; Path=/` and links to `/page2`, so a
//!   run that keeps one jar offers `probe=1` at `/page2` and a run that does not
//!   keep one does not;
//! - `/page2` answers content only, so nothing it does can explain a cookie on
//!   its own arrival.
//!
//! | Test | Spec question |
//! |------|---------------|
//! | `operation_scope_gives_every_operation_its_own_jar` | `operation` does not survive the operation |
//! | `session_scope_keeps_the_jar_inside_the_run` | `session` keeps the run's jar for the run |
//! | `the_flag_outranks_the_config_file` | rank: `flag` beats `config file` |
//! | `the_config_file_outranks_the_default` | rank: `config file` beats `default` |
//! | `the_config_file_routes_the_scope_through_from_str` | the file route parses through `JarScope::FromStr` |
//! | `an_invalid_config_scope_exits_78_with_the_from_str_options` | an invalid value fails the run (78) |
//!
//! The invalid-value case derives its expected message from
//! [`JarScope::FromStr`](std::str::FromStr) itself, so a route that matched a
//! literal list of three scope names instead of delegating to the parser cannot
//! pass it.

#[path = "common/mod.rs"]
mod common;

use std::path::{Path, PathBuf};
use std::process::Output;

use common::cli_harness::std_cmd;
use webfang_core::domain::JarScope;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Body long enough to clear the minimum-content guard on both pages.
const FILLER: &str = "The harbor ledger records every tide that ever reached the stone quay, \
     and the clerks copy each entry twice so no storm can erase the account of what the sea \
     returned to them.";

fn page_body(link: Option<&str>) -> String {
    let anchor = link.map_or_else(String::new, |href| {
        format!(r#"<p><a href="{href}">next page</a></p>"#)
    });
    format!(
        "<html><head><title>Page</title></head><body><article><h1>Page</h1><p>{FILLER}</p>{anchor}</article></body></html>"
    )
}

/// One ephemeral site plus the run's output directory.
struct Site {
    server: MockServer,
    out: tempfile::TempDir,
}

impl Site {
    /// Start the mock site: `/seed` sets a cookie and links to `/page2`.
    async fn start() -> Self {
        let server = MockServer::start().await;
        let link = format!("{}/page2", server.uri());
        Mock::given(method("GET"))
            .and(path("/seed"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("Set-Cookie", "probe=1; Path=/")
                    .set_body_string(page_body(Some(&link))),
            )
            .mount(&server)
            .await;
        // `/page2` sets the same cookie as `/seed`: in the two-page sitemap
        // cases either page can be the first operation, so BOTH must leave a
        // cookie behind for the assertion to be order-independent.
        Mock::given(method("GET"))
            .and(path("/page2"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("Set-Cookie", "probe=1; Path=/")
                    .set_body_string(page_body(None)),
            )
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/robots.txt"))
            .respond_with(ResponseTemplate::new(200).set_body_string("User-agent: *\nAllow: /\n"))
            .mount(&server)
            .await;
        Self {
            server,
            out: tempfile::TempDir::new().expect("create temp output dir"),
        }
    }

    /// Every cookie header the site observed at `path`, in arrival order.
    ///
    /// `None` is an arrival that carried no cookie at all — the answer
    /// `operation` owes made visible.
    async fn cookies_at(&self, path: &str) -> Vec<Option<String>> {
        self.server
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|request| request.url.path() == path)
            .map(|request| {
                request
                    .headers
                    .get("cookie")
                    .and_then(|value| value.to_str().ok())
                    .map(str::to_owned)
            })
            .collect()
    }

    /// The cookie header of every arrival at `paths`, in ARRIVAL order.
    ///
    /// The scrape phase may visit the sitemap's URLs in any order, so a
    /// two-page assertion reads the sequence — "the first operation starts
    /// clean, the second sees what the first stored" — instead of assuming
    /// which page came first.
    async fn cookies_in_arrival_order(&self, paths: &[&str]) -> Vec<Option<String>> {
        self.server
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|request| paths.contains(&request.url.path()))
            .map(|request| {
                request
                    .headers
                    .get("cookie")
                    .and_then(|value| value.to_str().ok())
                    .map(str::to_owned)
            })
            .collect()
    }

    /// The seed URL the run starts from.
    fn seed(&self) -> String {
        format!("{}/seed", self.server.uri())
    }

    /// Publish a sitemap naming `/seed` and `/page2`, so the SCRAPE phase — not
    /// the discovery crawl — fetches both inside one run.
    ///
    /// Sitemap discovery reads only the XML, so every `/seed` and `/page2`
    /// arrival belongs to the run's scrape stack. With concurrency 1 the order
    /// is the sitemap's own: `/seed` first, `/page2` after it.
    async fn publish_sitemap(&self) {
        let body = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
  <url><loc>{}/seed</loc></url>
  <url><loc>{}/page2</loc></url>
</urlset>
"#,
            self.server.uri(),
            self.server.uri()
        );
        Mock::given(method("GET"))
            .and(path("/sitemap.xml"))
            .respond_with(ResponseTemplate::new(200).set_body_string(body))
            .mount(&self.server)
            .await;
    }
}

/// A config file carrying one `cookie_jar_scope` line, plus its directory.
///
/// The directory owns the lifetime: dropping it removes the file.
fn config_file(scope_line: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::TempDir::new().expect("create temp config dir");
    let path = dir.path().join("config.toml");
    std::fs::write(&path, format!("{scope_line}\n")).expect("write temp config");
    (dir, path)
}

/// Run the binary over `site` with the optional config file and scope flag.
///
/// `--delay-ms 0` keeps the run unpaced; `--max-depth 1` keeps it to the seed
/// and the one link it publishes, so both pages are fetched in the same run.
fn run(site: &Site, config: Option<&Path>, flag: Option<&str>) -> Output {
    let mut cmd = std_cmd();
    cmd.arg("--url")
        .arg(site.seed())
        .arg("--output")
        .arg(site.out.path())
        .arg("--max-depth")
        .arg("1")
        .arg("--delay-ms")
        .arg("0");
    if let Some(config) = config {
        cmd.env("WEBFANG_CONFIG", config);
    }
    if let Some(flag) = flag {
        cmd.arg("--cookie-jar-scope").arg(flag);
    }
    cmd.output().expect("the binary must be spawnable")
}

/// Run the SCRAPE phase over `site`'s sitemap: `--use-sitemap` makes discovery
/// read only the XML, so both pages are fetched by the run's scrape stack, in
/// sitemap order (`--concurrency 1`).
fn run_sitemap(site: &Site, flag: &str) -> Output {
    let mut cmd = std_cmd();
    cmd.arg("--url")
        .arg(format!("{}/", site.server.uri()))
        .arg("--use-sitemap")
        .arg("--output")
        .arg(site.out.path())
        .arg("--concurrency")
        .arg("1")
        .arg("--delay-ms")
        .arg("0")
        .arg("--cookie-jar-scope")
        .arg(flag);
    cmd.output().expect("the binary must be spawnable")
}

/// The rejection text [`JarScope::FromStr`](std::str::FromStr) produces for a
/// value that names no scope — derived from the parser, never copied.
fn from_str_rejection(value: &str) -> String {
    value
        .parse::<JarScope>()
        .expect_err("the value must not name a scope")
}

/// A stderr rendered for an assertion message, so a RED prints the run's own
/// explanation instead of only the assertion's.
fn stderr_of(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// `operation` buys isolation: one fresh jar per operation, so the cookie
/// `/seed` set is not offered at `/page2`, whatever fetch path the run takes.
#[tokio::test]
async fn operation_scope_gives_every_operation_its_own_jar() {
    let site = Site::start().await;

    let output = run(&site, None, Some("operation"));

    assert!(
        output.status.success(),
        "the crawl must succeed: {}",
        stderr_of(&output)
    );
    let observed = site.cookies_at("/page2").await;
    assert!(
        !observed.is_empty(),
        "the crawl must fetch `/page2` (the link the seed publishes)"
    );
    assert_eq!(
        observed,
        vec![None; observed.len()],
        "an `operation`-scoped run must not offer `/seed`'s cookie at `/page2`; \
         stderr: {}",
        stderr_of(&output)
    );
}

/// `session` keeps one jar for the run: `/seed`'s cookie IS offered at
/// `/page2`, because both operations belong to the same CLI session.
#[tokio::test]
async fn session_scope_keeps_the_jar_inside_the_run() {
    let site = Site::start().await;

    let output = run(&site, None, Some("session"));

    assert!(
        output.status.success(),
        "the crawl must succeed: {}",
        stderr_of(&output)
    );
    let observed = site.cookies_at("/page2").await;
    assert!(
        !observed.is_empty(),
        "the crawl must fetch `/page2` (the link the seed publishes)"
    );
    assert!(
        observed.iter().any(|cookie| cookie.is_some()),
        "a `session`-scoped run must offer `/seed`'s cookie at `/page2`; \
         observed {observed:?}; stderr: {}",
        stderr_of(&output)
    );
}

/// The same two answers through the run's SECOND fetch stack: sitemap mode
/// never captures bodies, so `/seed` and `/page2` are both fetched by the
/// scrape stack (`Container::scrape_downloader_spec`), not by discovery.
///
/// `operation` must keep them apart there too — a scope wired only into the
/// discovery stack would leave the scrape stack serving one jar for the run,
/// which is the half-inert shape this slice exists to close.
#[tokio::test]
async fn the_scrape_stack_keeps_operations_apart() {
    let site = Site::start().await;
    site.publish_sitemap().await;

    let output = run_sitemap(&site, "operation");

    assert!(
        output.status.success(),
        "the sitemap run must succeed: {}",
        stderr_of(&output)
    );
    let observed = site.cookies_in_arrival_order(&["/seed", "/page2"]).await;
    assert_eq!(
        observed.len(),
        2,
        "the scrape phase must fetch both pages the sitemap names; got {observed:?}"
    );
    assert_eq!(
        observed,
        vec![None; observed.len()],
        "an `operation`-scoped scrape must not offer the first operation's \
         cookie to the second; stderr: {}",
        stderr_of(&output)
    );
}

/// The preserve half of the same stack: with `session` the two pages ARE one
/// jar, so `/seed`'s cookie reaches `/page2`. This is today's behavior and must
/// stay it — the wiring may not change what a non-`operation` run does.
#[tokio::test]
async fn the_scrape_stack_keeps_one_jar_for_the_run() {
    let site = Site::start().await;
    site.publish_sitemap().await;

    let output = run_sitemap(&site, "session");

    assert!(
        output.status.success(),
        "the sitemap run must succeed: {}",
        stderr_of(&output)
    );
    let observed = site.cookies_in_arrival_order(&["/seed", "/page2"]).await;
    assert_eq!(
        observed.len(),
        2,
        "the scrape phase must fetch both pages the sitemap names; got {observed:?}"
    );
    assert_eq!(
        observed[0], None,
        "the first operation starts from a jar with nothing stored"
    );
    assert_eq!(
        observed[1],
        Some("probe=1".to_string()),
        "a `session`-scoped scrape keeps ONE jar for the run, so the second \
         operation sees the first one's cookie; stderr: {}",
        stderr_of(&output)
    );
}

/// Rank 1: an explicit `--cookie-jar-scope operation` outranks
/// `cookie_jar_scope = "session"` from the config file.
#[tokio::test]
async fn the_flag_outranks_the_config_file() {
    let site = Site::start().await;
    let (_config_dir, config) = config_file(r#"cookie_jar_scope = "session""#);

    let output = run(&site, Some(&config), Some("operation"));

    assert!(
        output.status.success(),
        "the crawl must succeed: {}",
        stderr_of(&output)
    );
    let observed = site.cookies_at("/page2").await;
    assert!(
        !observed.is_empty(),
        "the crawl must fetch `/page2` (the link the seed publishes)"
    );
    assert_eq!(
        observed,
        vec![None; observed.len()],
        "the flag's `operation` must outrank the file's `session`; stderr: {}",
        stderr_of(&output)
    );
}

/// Rank 2: `cookie_jar_scope = "operation"` in the config file outranks the
/// default (`session`), so the cookie does not survive.
#[tokio::test]
async fn the_config_file_outranks_the_default() {
    let site = Site::start().await;
    let (_config_dir, config) = config_file(r#"cookie_jar_scope = "operation""#);

    let output = run(&site, Some(&config), None);

    assert!(
        output.status.success(),
        "the crawl must succeed: {}",
        stderr_of(&output)
    );
    let observed = site.cookies_at("/page2").await;
    assert!(
        !observed.is_empty(),
        "the crawl must fetch `/page2` (the link the seed publishes)"
    );
    assert_eq!(
        observed,
        vec![None; observed.len()],
        "the config file's `operation` must outrank the `session` default; \
         stderr: {}",
        stderr_of(&output)
    );
}

/// The file route is the parser's route: a valid value is APPLIED (not reported
/// as an unapplied key) and an unknown one is the parser's rejection.
#[tokio::test]
async fn the_config_file_routes_the_scope_through_from_str() {
    let site = Site::start().await;
    let (_config_dir, config) = config_file(r#"cookie_jar_scope = "operation""#);

    let output = run(&site, Some(&config), None);

    let stderr = stderr_of(&output);
    assert!(
        !stderr.contains("declares cookie_jar_scope"),
        "a modeled `cookie_jar_scope` must not be reported as a key this version \
         does not apply; stderr: {stderr}"
    );
}

/// An invalid `cookie_jar_scope` fails the run with the configuration exit code
/// and the parser's own message — never a silent default.
#[tokio::test]
async fn an_invalid_config_scope_exits_78_with_the_from_str_options() {
    let site = Site::start().await;
    let (_config_dir, config) = config_file(r#"cookie_jar_scope = "cookie""#);

    let output = run(&site, Some(&config), None);

    assert_eq!(
        output.status.code(),
        Some(78),
        "an invalid config value is a configuration error (78); stderr: {}",
        stderr_of(&output)
    );
    let expected = from_str_rejection("cookie");
    assert!(
        stderr_of(&output).contains(&expected),
        "the failure must carry `JarScope::FromStr`'s own message {expected:?}; \
         stderr: {}",
        stderr_of(&output)
    );
    assert!(
        site.cookies_at("/page2").await.is_empty(),
        "a rejected configuration must not reach the network"
    );
}
