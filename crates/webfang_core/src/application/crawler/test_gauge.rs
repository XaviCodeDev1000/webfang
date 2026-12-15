//! Shared test fixture for the R2-1 six-node diagnostic (#1215): one
//! in-flight gauge wired as a wiremock responder, counting every request
//! and the high-water mark of concurrent responses so a scheduler bound
//! derived from an operator override is observable end to end.
//!
//! Both consumers (the batch processor's seed-only pin and the discovery
//! BFS pin) mount the SAME topology — seed + 5 leaves — so the gauge lives
//! here once instead of as two detector-counted copies. Test-only.

#![cfg(test)]

use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
use std::sync::Arc;

/// Counts every request and the concurrent-response high-water mark over
/// the seed + 5 leaves star topology.
pub(crate) struct SixNodeGauge {
    pub(crate) inflight: Arc<AtomicUsize>,
    pub(crate) max_inflight: Arc<AtomicUsize>,
    pub(crate) total_requests: Arc<AtomicUsize>,
    pub(crate) seed_uri: String,
}

impl Clone for SixNodeGauge {
    fn clone(&self) -> Self {
        Self {
            inflight: Arc::clone(&self.inflight),
            max_inflight: Arc::clone(&self.max_inflight),
            total_requests: Arc::clone(&self.total_requests),
            seed_uri: self.seed_uri.clone(),
        }
    }
}

impl SixNodeGauge {
    /// A fresh gauge with all counters at zero, announcing `seed_uri`.
    pub(crate) fn new(seed_uri: String) -> Self {
        Self {
            inflight: Arc::new(AtomicUsize::new(0)),
            max_inflight: Arc::new(AtomicUsize::new(0)),
            total_requests: Arc::new(AtomicUsize::new(0)),
            seed_uri,
        }
    }
}

impl wiremock::Respond for SixNodeGauge {
    fn respond(&self, request: &wiremock::Request) -> wiremock::ResponseTemplate {
        let current = self.inflight.fetch_add(1, AtomicOrdering::SeqCst) + 1;
        self.max_inflight.fetch_max(current, AtomicOrdering::SeqCst);
        self.total_requests.fetch_add(1, AtomicOrdering::SeqCst);
        // Force overlap when the scheduler bound allows parallel fetches,
        // so an over-broad bound is actually observed by the high-water mark.
        std::thread::sleep(std::time::Duration::from_millis(30));
        self.inflight.fetch_sub(1, AtomicOrdering::SeqCst);
        if request.url.path() == "/" {
            let links: String = (0..5)
                .map(|i| format!(r#"<a href="{}/p{i}">n{i}</a>"#, self.seed_uri))
                .collect();
            wiremock::ResponseTemplate::new(200)
                .set_body_string(format!("<html><body>{links}</body></html>"))
        } else {
            wiremock::ResponseTemplate::new(200).set_body_string("<html><body>leaf</body></html>")
        }
    }
}
