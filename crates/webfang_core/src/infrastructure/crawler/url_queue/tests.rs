//! `UrlQueue` unit tests — moved out of `url_queue.rs` verbatim (file-size
//! ratchet); the module still sees its parent through `super::*`.

use super::*;
use url::Url;

fn create_test_url(path: &str) -> DiscoveredUrl {
    let url = Url::parse(&format!("https://example.com{path}")).unwrap();
    let parent = Url::parse("https://example.com/").unwrap();
    DiscoveredUrl::html(url, 0, parent)
}

fn create_test_url_with_depth(path: &str, depth: u8) -> DiscoveredUrl {
    let url = Url::parse(&format!("https://example.com{path}")).unwrap();
    let parent = Url::parse("https://example.com/").unwrap();
    DiscoveredUrl::html(url, depth, parent)
}

/// Build a DiscoveredUrl from an arbitrary absolute URL string.
fn push_with_url(raw: &str) -> DiscoveredUrl {
    let url = Url::parse(raw).unwrap();
    let parent = Url::parse("https://example.com/").unwrap();
    DiscoveredUrl::html(url, 0, parent)
}

#[tokio::test]
async fn test_url_queue_new() {
    let queue = UrlQueue::new();
    assert!(queue.is_empty().await);
    assert_eq!(queue.len().await, 0);
    assert_eq!(queue.seen_count(), 0);
}

#[tokio::test]
async fn test_url_queue_push_pop() {
    let queue = UrlQueue::new();

    let url1 = create_test_url("/page1");
    let url2 = create_test_url("/page2");

    assert!(queue.push(url1).await);
    assert!(queue.push(url2).await);

    assert_eq!(queue.len().await, 2);
    assert_eq!(queue.seen_count(), 2);

    let popped = queue.pop().await;
    assert!(popped.is_some());
    // Both have same priority (Link=200), order is undefined but both are valid

    assert_eq!(queue.len().await, 1);
}

#[tokio::test]
async fn test_url_queue_duplicate_detection() {
    let queue = UrlQueue::new();

    let url1 = create_test_url("/page1");
    let url2 = create_test_url("/page1"); // Same URL

    assert!(queue.push(url1).await);
    assert!(!queue.push(url2).await); // Duplicate

    assert_eq!(queue.len().await, 1);
    assert_eq!(queue.seen_count(), 1);
}

#[tokio::test]
async fn test_url_queue_cross_normalization_www_collapses() {
    // www-vs-bare (#517): same document reached via www and bare host is
    // one queue entry.
    let queue = UrlQueue::new();
    assert!(queue.push(create_test_url("/page")).await);
    assert!(
        !queue
            .push(push_with_url("https://www.example.com/page"))
            .await
    );
    assert_eq!(queue.len().await, 1);
}

#[tokio::test]
async fn test_url_queue_cross_normalization_fragment_collapses() {
    // fragments (#517): a fragment is not part of the document identity.
    let queue = UrlQueue::new();
    assert!(queue.push(create_test_url("/page")).await);
    assert!(
        !queue
            .push(push_with_url("https://example.com/page#section"))
            .await
    );
    assert_eq!(queue.len().await, 1);
}

#[tokio::test]
async fn test_url_queue_cross_normalization_query_collapses() {
    // query strings (#517): query parameters are removed entirely for
    // dedup (remove_query_parameters: All), so a seed with a tracking
    // query is the same document as the bare link.
    let queue = UrlQueue::new();
    assert!(queue.push(create_test_url("/page")).await);
    assert!(
        !queue
            .push(push_with_url("https://example.com/page?a=1&b=2"))
            .await
    );
    assert_eq!(queue.len().await, 1);
}

#[tokio::test]
async fn test_url_queue_empty_pop() {
    let queue = UrlQueue::new();
    assert!(queue.pop().await.is_none());
}

#[tokio::test]
async fn test_url_queue_clear() {
    let queue = UrlQueue::new();

    queue.push(create_test_url("/page1")).await;
    queue.push(create_test_url("/page2")).await;

    assert_eq!(queue.len().await, 2);

    queue.clear().await;

    assert_eq!(queue.len().await, 0);
    assert_eq!(queue.seen_count(), 2); // Seen set not cleared
}

#[tokio::test]
async fn test_url_queue_multiple_urls() {
    let queue = UrlQueue::new();

    for i in 0..10 {
        let url = create_test_url(&format!("/page{i}"));
        assert!(queue.push(url).await);
    }

    assert_eq!(queue.len().await, 10);
    assert_eq!(queue.seen_count(), 10);

    // Pop all
    for _ in 0..10 {
        assert!(queue.pop().await.is_some());
    }

    assert!(queue.is_empty().await);
}

#[tokio::test]
async fn test_url_queue_drain_all() {
    let queue = UrlQueue::new();

    queue.push(create_test_url("/page1")).await;
    queue.push(create_test_url("/page2")).await;
    queue.push(create_test_url("/page3")).await;

    assert_eq!(queue.len().await, 3);

    let drained = queue.drain_all().await;

    assert_eq!(drained.len(), 3);
    assert!(queue.is_empty().await);

    // Re-pushing same URLs should fail (dedup via seen set)
    assert!(!queue.push(create_test_url("/page1")).await);
    assert!(!queue.push(create_test_url("/page2")).await);
    assert!(!queue.push(create_test_url("/page3")).await);
}

// Priority scheduling tests

#[tokio::test]
async fn test_sitemap_higher_priority_than_link() {
    let queue = UrlQueue::new();

    // Push a link URL first
    let link_url = create_test_url("/link-page");
    assert!(queue.push_prioritized(link_url, UrlSource::Link).await);

    // Push a sitemap URL second
    let sitemap_url = create_test_url("/sitemap-page");
    assert!(
        queue
            .push_prioritized(sitemap_url, UrlSource::Sitemap)
            .await
    );

    // Sitemap should come out first (higher priority)
    let popped = queue.pop().await.unwrap();
    assert_eq!(popped.url.path(), "/sitemap-page");
}

#[tokio::test]
async fn test_seed_highest_priority() {
    let queue = UrlQueue::new();

    // Push link, sitemap, and seed URLs
    assert!(
        queue
            .push_prioritized(create_test_url("/link"), UrlSource::Link)
            .await
    );
    assert!(
        queue
            .push_prioritized(create_test_url("/sitemap"), UrlSource::Sitemap)
            .await
    );
    assert!(
        queue
            .push_prioritized(create_test_url("/seed"), UrlSource::Seed)
            .await
    );

    // Seed should come first
    let popped = queue.pop().await.unwrap();
    assert_eq!(popped.url.path(), "/seed");

    // Sitemap should come second
    let popped = queue.pop().await.unwrap();
    assert_eq!(popped.url.path(), "/sitemap");

    // Link should come last
    let popped = queue.pop().await.unwrap();
    assert_eq!(popped.url.path(), "/link");
}

#[tokio::test]
async fn test_depth_reduces_priority() {
    let queue = UrlQueue::new();

    // Push a deep link URL (depth 5)
    let deep_url = create_test_url_with_depth("/deep-page", 5);
    assert!(queue.push_prioritized(deep_url, UrlSource::Link).await);

    // Push a shallow link URL (depth 1)
    let shallow_url = create_test_url_with_depth("/shallow-page", 1);
    assert!(queue.push_prioritized(shallow_url, UrlSource::Link).await);

    // Shallow should come first (higher priority due to less depth penalty)
    let popped = queue.pop().await.unwrap();
    assert_eq!(popped.url.path(), "/shallow-page");
}

#[tokio::test]
async fn test_priority_ordering() {
    let queue = UrlQueue::new();

    // Push URLs with different priorities
    assert!(
        queue
            .push_prioritized(create_test_url("/low"), UrlSource::Link)
            .await
    );
    assert!(
        queue
            .push_prioritized(create_test_url("/high"), UrlSource::Seed)
            .await
    );
    assert!(
        queue
            .push_prioritized(create_test_url("/mid"), UrlSource::Sitemap)
            .await
    );

    // Pop should return in priority order: high > mid > low
    assert_eq!(queue.pop().await.unwrap().url.path(), "/high");
    assert_eq!(queue.pop().await.unwrap().url.path(), "/mid");
    assert_eq!(queue.pop().await.unwrap().url.path(), "/low");
}

#[tokio::test]
async fn test_drain_all_priority_order() {
    let queue = UrlQueue::new();

    // Push URLs with different priorities
    assert!(
        queue
            .push_prioritized(create_test_url("/low"), UrlSource::Link)
            .await
    );
    assert!(
        queue
            .push_prioritized(create_test_url("/high"), UrlSource::Seed)
            .await
    );
    assert!(
        queue
            .push_prioritized(create_test_url("/mid"), UrlSource::Sitemap)
            .await
    );

    // Drain should return in priority order
    let drained = queue.drain_all().await;
    assert_eq!(drained.len(), 3);
    assert_eq!(drained[0].url.path(), "/high");
    assert_eq!(drained[1].url.path(), "/mid");
    assert_eq!(drained[2].url.path(), "/low");
}

// -- snapshot_urls_bounded (#1823) --

#[tokio::test]
async fn test_snapshot_urls_bounded_top_n_in_priority_order() {
    let queue = UrlQueue::new();

    assert!(
        queue
            .push_prioritized(create_test_url("/low"), UrlSource::Link)
            .await
    );
    assert!(
        queue
            .push_prioritized(create_test_url("/high"), UrlSource::Seed)
            .await
    );
    assert!(
        queue
            .push_prioritized(create_test_url("/mid"), UrlSource::Sitemap)
            .await
    );

    // The bounded snapshot must yield the same order the crawler pops.
    let urls = queue.snapshot_urls_bounded(2).await;
    assert_eq!(urls.len(), 2);
    assert!(urls[0].ends_with("/high"), "got {urls:?}");
    assert!(urls[1].ends_with("/mid"), "got {urls:?}");
}

#[tokio::test]
async fn test_snapshot_urls_bounded_reversed_url_tiebreak() {
    let queue = UrlQueue::new();

    // Equal priorities: the total order breaks ties by the REVERSED URL,
    // so the lexicographically smallest URL pops first (F-13).
    assert!(queue.push(create_test_url("/b")).await);
    assert!(queue.push(create_test_url("/a")).await);

    let urls = queue.snapshot_urls_bounded(2).await;
    assert_eq!(urls.len(), 2);
    assert!(urls[0].ends_with("/a"), "got {urls:?}");
    assert!(urls[1].ends_with("/b"), "got {urls:?}");
}

#[tokio::test]
async fn test_snapshot_urls_bounded_does_not_consume() {
    let queue = UrlQueue::new();

    for i in 0..3 {
        assert!(queue.push(create_test_url(&format!("/page{i}"))).await);
    }

    let urls = queue.snapshot_urls_bounded(2).await;
    assert_eq!(urls.len(), 2);
    assert_eq!(queue.len().await, 3, "snapshot must not consume the queue");

    // A later drain still yields everything.
    let drained = queue.drain_all().await;
    assert_eq!(drained.len(), 3);
}

#[tokio::test]
async fn test_snapshot_urls_bounded_larger_than_queue_returns_all() {
    let queue = UrlQueue::new();

    assert!(queue.push(create_test_url("/one")).await);
    assert!(queue.push(create_test_url("/two")).await);

    let urls = queue.snapshot_urls_bounded(10).await;
    assert_eq!(urls.len(), 2);
    assert_eq!(queue.len().await, 2, "oversized n must not consume either");
}

#[tokio::test]
async fn test_snapshot_urls_bounded_zero_returns_empty() {
    let queue = UrlQueue::new();

    assert!(queue.push(create_test_url("/one")).await);

    let urls = queue.snapshot_urls_bounded(0).await;
    assert!(urls.is_empty());
    assert_eq!(queue.len().await, 1);
}

#[tokio::test]
async fn test_snapshot_urls_bounded_empty_queue_returns_empty() {
    let queue = UrlQueue::new();
    assert!(queue.snapshot_urls_bounded(5).await.is_empty());
}

#[tokio::test]
async fn test_snapshot_urls_bounded_matches_drain_all_order() {
    let queue = UrlQueue::new();

    assert!(
        queue
            .push_prioritized(create_test_url("/low"), UrlSource::Link)
            .await
    );
    assert!(
        queue
            .push_prioritized(create_test_url("/high"), UrlSource::Seed)
            .await
    );
    assert!(
        queue
            .push_prioritized(create_test_url("/mid"), UrlSource::Sitemap)
            .await
    );
    assert!(
        queue
            .push_prioritized(create_test_url("/another-low"), UrlSource::Link)
            .await
    );

    // Snapshot first (non-consuming), then drain: the bounded snapshot
    // must equal the first n of the true pop order.
    let snapshot = queue.snapshot_urls_bounded(3).await;
    let drained = queue.drain_all().await;
    let expected: Vec<String> = drained.iter().take(3).map(|d| d.url.to_string()).collect();

    assert_eq!(snapshot, expected);
}

#[tokio::test]
async fn test_peek_shows_highest_priority() {
    let queue = UrlQueue::new();

    assert!(
        queue
            .push_prioritized(create_test_url("/link"), UrlSource::Link)
            .await
    );
    assert!(
        queue
            .push_prioritized(create_test_url("/seed"), UrlSource::Seed)
            .await
    );

    let peeked = queue.peek().await.unwrap();
    assert_eq!(peeked.url.path(), "/seed");

    // Queue should not be modified
    assert_eq!(queue.len().await, 2);
}

#[tokio::test]
async fn test_minimum_priority_floor() {
    // Test that very deep URLs still have minimum priority of 1
    let url = create_test_url_with_depth("/very-deep", 255);
    let prioritized = PrioritizedUrl::from_source(url, UrlSource::Link);
    assert_eq!(prioritized.priority, 1);
}

#[test]
fn test_prioritized_url_ordering() {
    let url = create_test_url("/test");
    let high = PrioritizedUrl::new(url.clone(), 1000);
    let low = PrioritizedUrl::new(url.clone(), 100);
    let mid = PrioritizedUrl::new(url.clone(), 500);

    assert!(high > low);
    assert!(high > mid);
    assert!(mid > low);
    assert_eq!(
        high.cmp(&PrioritizedUrl::new(url.clone(), 1000)),
        Ordering::Equal
    );
}
