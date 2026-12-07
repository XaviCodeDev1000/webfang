//! `Crawl-delay` opt-in (#3138 T2), kept in its own module so the crawler
//! group file stays within its file-size ratchet.
use super::{DefaultValue, OptionSpec, ValueKind};

/// `--honor-crawl-delay`
pub const HONOR_CRAWL_DELAY: OptionSpec = OptionSpec {
    id: "honor_crawl_delay",
    value_name: "HONOR_CRAWL_DELAY",
    long: "honor-crawl-delay",
    short: None,
    aliases: &[],
    env: Some("WEBFANG_HONOR_CRAWL_DELAY"),
    default: Some(DefaultValue::Bool(false)),
    nullable: false,
    description_override: None,
    help: "Honor the site's robots.txt Crawl-delay, spacing this crawl's requests to each origin (off by default: the directive is widely mis-grouped and Google does not support it)",
    heading: Some("Competitive Features"),
    kind: ValueKind::Bool,
    visible_aliases: &[],
    feature_gate: None,
    value_delimiter: None,
};
