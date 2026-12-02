use super::*;
use crate::infrastructure::observability::memory_probe;

#[test]
fn probe_robots_cache_growth_5k_hosts() {
    const N: usize = 5_000;
    let cache = new_robots_cache();
    let before = memory_probe::rss_bytes();

    for i in 0..N {
        // NoRobots is the lightest cached state; Rules entries are strictly
        // larger and Unreachable adds two fields, so this stays a
        // conservative lower bound per origin.
        cache.insert(
            format!("probe-{i}.example.com"),
            init_cache_cell(RobotsCacheEntry::NoRobots),
        );
    }

    let after = memory_probe::rss_bytes();
    assert_eq!(cache.len(), N);
    memory_probe::append_report(
        "BEFORE — robots cache",
        &format!(
            "entries={} (NoRobots lower bound) rss_before={} rss_after={} delta={}",
            cache.len(),
            memory_probe::fmt_rss(before),
            memory_probe::fmt_rss(after),
            memory_probe::fmt_rss(after.and_then(|a| before.map(|b| a.saturating_sub(b)))),
        ),
    );
}
