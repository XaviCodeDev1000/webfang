//! RED harness for #3320: both files the issue names must keep the 450-line
//! working margin. This harness is temporary — the extraction commit removes
//! it so the net diff carries no test change (the issue's acceptance), and
//! permanent enforcement stays with `scripts/check_file_size.sh`.

const ENGINE_RS: &str = include_str!("../engine.rs");
const CRAWL_OPTIONS_RS: &str = include_str!("../../crawl_options/mod.rs");

/// The acceptance target #3320 sets for both files.
const CEILING: usize = 450;

fn line_count(source: &str) -> usize {
    source.lines().count()
}

#[test]
fn engine_rs_keeps_the_450_line_margin() {
    let lines = line_count(ENGINE_RS);
    assert!(
        lines <= CEILING,
        "engine.rs has {lines} lines, over the #3320 working margin of {CEILING}"
    );
}

#[test]
fn crawl_options_rs_keeps_the_450_line_margin() {
    let lines = line_count(CRAWL_OPTIONS_RS);
    assert!(
        lines <= CEILING,
        "crawl_options/mod.rs has {lines} lines, over the #3320 working margin of {CEILING}"
    );
}
