//! Sibling test module for [`extract_links_with_policy`] (#3570, phase 2).
//!
//! `link_extractor.rs` sits at its 741-line ratchet baseline, so these tests
//! live OUTSIDE it and are mounted back through `#[path]` — the same shape
//! `compression_handler_trace_tests.rs` already uses. They pin the T2.1/D2
//! contract: the repeat check compares each anchor's CANONICAL key against
//! the RAW URLs collected so far, so an exact raw repeat drops while query
//! VARIANTS survive extraction — the frontier decides variant distinctness
//! (`query_duplicates_rejected`, #3336).

use crate::domain::crawler_port::DedupQueryPolicy;
use crate::infrastructure::crawler::link_extractor::extract_links_with_policy;

#[cfg_attr(miri, ignore)] // scraper::Selector servo_arc UB
#[test]
fn the_raw_repeat_drops_while_query_variants_survive_extraction() {
    let html = r#"
        <html><body>
            <a href="https://example.com/page">exact repeat</a>
            <a href="https://example.com/page">same spelling again</a>
            <a href="https://example.com/page?utm_source=rss">rss variant</a>
            <a href="https://example.com/page?utm_source=news">news variant</a>
        </body></html>
    "#;

    // Under `Drop` the canonical key of EVERY spelling here is
    // `https://example.com/page` (the query is stripped wholesale), and the
    // raw query-less spelling is already in the vector — so the exact repeat
    // AND both variants collapse onto the first raw spelling AT EXTRACTION.
    // A variant collapses here only when a raw spelling of the stripped key
    // precedes it; the frontier still decides variant distinctness when no
    // raw twin exists (`query_duplicates_rejected`).
    let dropped =
        extract_links_with_policy(html, "https://example.com", DedupQueryPolicy::Drop).unwrap();
    assert_eq!(
        dropped,
        vec!["https://example.com/page"],
        "Drop: the exact repeat and both utm variants collapse onto the first raw spelling"
    );

    // Under `Keep` the query is part of the identity, so the exact repeat is
    // the only collapse — all three distinct spellings survive, in order.
    let kept =
        extract_links_with_policy(html, "https://example.com", DedupQueryPolicy::Keep).unwrap();
    assert_eq!(
        kept,
        vec![
            "https://example.com/page",
            "https://example.com/page?utm_source=rss",
            "https://example.com/page?utm_source=news",
        ],
        "Keep: only the exact repeat drops; both variants survive"
    );
}

#[cfg_attr(miri, ignore)] // scraper::Selector servo_arc UB
#[test]
fn a_keep_policy_repeat_of_the_same_query_spelling_still_drops() {
    let html = r#"
        <html><body>
            <a href="https://example.com/list?page=1&sort=asc">first</a>
            <a href="https://example.com/list?page=1&sort=asc">exact repeat</a>
            <a href="https://example.com/list?page=2">other page</a>
        </body></html>
    "#;

    let links =
        extract_links_with_policy(html, "https://example.com", DedupQueryPolicy::Keep).unwrap();
    assert_eq!(
        links,
        vec![
            "https://example.com/list?page=1&sort=asc",
            "https://example.com/list?page=2",
        ],
        "Keep: an exact spelling repeat still drops; a different page survives"
    );
}

#[cfg_attr(miri, ignore)] // scraper::Selector servo_arc UB
#[test]
fn a_paginated_seed_survives_extraction_and_the_frontier_decides_distinctness() {
    // R-17: the paginated shape that motivated the frontier-owned decision.
    // page=1 and page=2 carry no raw twin of their stripped key, so both
    // survive extraction; the frontier collapses page=2 and feeds
    // `query_duplicates_rejected` — never extraction.
    let html = r#"
        <html><body>
            <a href="https://example.com/list?page=1">page 1</a>
            <a href="https://example.com/list?page=2">page 2</a>
            <a href="https://example.com/list?page=3">page 3</a>
        </body></html>
    "#;

    let dropped =
        extract_links_with_policy(html, "https://example.com", DedupQueryPolicy::Drop).unwrap();
    assert_eq!(
        dropped,
        vec![
            "https://example.com/list?page=1",
            "https://example.com/list?page=2",
            "https://example.com/list?page=3",
        ],
        "no raw twin of the stripped key exists, so every page survives extraction"
    );

    let kept =
        extract_links_with_policy(html, "https://example.com", DedupQueryPolicy::Keep).unwrap();
    assert_eq!(
        kept, dropped,
        "Keep is indistinguishable here: the spellings differ by page"
    );
}
