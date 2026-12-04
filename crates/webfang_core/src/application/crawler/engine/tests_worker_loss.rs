//! Worker failures that used to succeed silently (#3163).
//!
//! Two panic paths, one shape: the work is gone and nothing says so.
//!
//! - a panicking RESULTS COLLECTOR worker took every already-collected page
//!   with it and `run()` answered `Ok` with zero pages and zero errors,
//! - a panicking CRAWL worker was counted as a `Panic` error, but the URL it
//!   was dispatched for only existed on the success arm of the join, so the
//!   operator could not tell which page vanished.

use super::super::tests_common::{entry_off, seed_page, session_engine, session_engine_with_sink};
use super::super::*;
use crate::application::crawler::collector::ResultsCollector;

/// #3163 (finding 1): a panicking collector worker must FAIL the run.
///
/// The worker owns the `Vec<DiscoveredUrl>`, so its panic drops every page the
/// crawl already collected. `collect()` logged the join error and returned
/// `Vec::new()`, the summary reported `total_pages = 0` with `error_count`
/// untouched, and the caller saw a clean, empty, successful crawl — the E13
/// "loses pages silently with exit 0" family with a runtime-wide blast radius.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[cfg_attr(
    miri,
    ignore = "btls-sys FFI (wreq Client via session_engine) not supported by Miri: TLS_method"
)]
async fn issue_3163_panicking_collector_worker_fails_the_run() {
    let _entry_off = entry_off();
    let (_server, seed) = seed_page("<html><body>seed</body></html>").await;
    let config = CrawlerConfig::builder(seed)
        .max_depth(0)
        .max_pages(1)
        .delay_ms(1)
        .timeout_secs(5)
        .ignore_robots(true)
        .build();
    let mut engine = session_engine(config);
    engine.collector = ResultsCollector::with_panicking_worker(8, 0);

    let result = engine.run().await;

    let error = result.expect_err("a panicking collector worker must not report an empty success");
    assert!(
        error.to_string().contains("collector worker panicked"),
        "the failure must name the collector worker, got: {error}"
    );
}

/// Sink that fails INSIDE the per-page worker.
///
/// `CrawlContentSink::capture` runs inline on the worker task, so a panic here
/// is a panicking crawl worker — the production shape of a bug in the capture
/// path, and the only way to make a live worker panic without inventing a
/// production seam (#3163).
struct PanickingSink;

impl crate::application::crawler::content_sink::CrawlContentSink for PanickingSink {
    fn capture(&self, _url: &str, _html: &str) {
        panic!("injected crawl worker panic (#3163)");
    }
}

/// #3163 (finding 2): a panicking crawl worker must NAME the page it lost.
///
/// The join error counted the panic — `error_count += 1`,
/// `breakdown[Panic] += 1` — but the URL only existed on the success arm of
/// the join, so no log line said WHICH page vanished. An operator reading the
/// run could not name the address to retry, and the failure read as an
/// anonymous internal error.
#[test]
#[cfg_attr(
    miri,
    ignore = "btls-sys FFI (wreq Client via session_engine) not supported by Miri: TLS_method"
)]
fn issue_3163_panicking_crawl_worker_names_the_url_it_lost() {
    use crate::infrastructure::observability::test_log_capture::LogBuffer;

    let _entry_off = entry_off();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("runtime");
    let (_server, mut engine, seed) = runtime.block_on(async {
        let (server, seed) = seed_page("<html><body>seed</body></html>").await;
        let config = CrawlerConfig::builder(seed.clone())
            .max_depth(0)
            .max_pages(1)
            .delay_ms(1)
            .timeout_secs(5)
            .ignore_robots(true)
            .build();
        let engine = session_engine_with_sink(config, Arc::new(PanickingSink));
        (server, engine, seed)
    });

    // The panic is reported on the loop thread, where this capture is installed.
    let logs = LogBuffer::run(|| {
        runtime.block_on(async {
            let result = engine.run().await.expect("the run itself still completes");
            assert_eq!(result.errors, 1, "the panic is counted as an error");
            assert_eq!(result.total_pages, 0, "the panicked page produced nothing");
        });
    });

    let text = logs.text();
    assert!(
        text.contains("crawl task panicked"),
        "the panic must be reported: {text}"
    );
    assert!(
        text.contains(seed.as_str()),
        "the report must name the page that vanished ({seed}): {text}"
    );
}

/// #3163 (finding 4): a REFUSED hand-off is not an accepted URL.
///
/// `send` counted the URL before awaiting the channel, so every message a
/// closed channel refused still raised `len()` — and, at close, the reported
/// `never_collected`. After the worker panics its receiver is gone for good,
/// so the refused send must leave the tally where the accepted one left it.
#[tokio::test]
async fn issue_3163_a_refused_hand_off_is_not_counted() {
    use crate::application::crawler::collector::CrawlMessage;
    use crate::domain::DiscoveredUrl;
    use url::Url;

    let parent = Url::parse("https://example.com/").expect("valid parent URL");
    let page = |path: &str| {
        let url = Url::parse(&format!("https://example.com{path}")).expect("valid URL");
        DiscoveredUrl::html(url, 0, parent.clone())
    };

    let collector = ResultsCollector::with_panicking_worker(8, 1);
    let sender = collector.clone();
    sender
        .send(CrawlMessage::success(page("/accepted")))
        .await
        .expect("the live worker accepts the first URL");

    // Joining the worker means its receiver is already gone when this
    // returns, so every later send is refused — deterministically.
    collector
        .collect()
        .await
        .expect_err("the injected panic must fail the run");

    assert!(
        sender
            .send(CrawlMessage::success(page("/refused")))
            .await
            .is_err(),
        "a closed channel must refuse the hand-off"
    );
    assert_eq!(
        sender.len(),
        1,
        "only the accepted URL may be counted; counting the attempt inflated the reported loss"
    );
}
