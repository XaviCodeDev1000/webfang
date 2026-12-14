//! The [`Downloader`](crate::infrastructure::downloader::Downloader) port surface of
//! [`WreqDownloader`](super::WreqDownloader).
//!
//! Moved verbatim out of `wreq_downloader.rs`: every method delegates to a parent
//! helper, and the parent file is capped by the file-size ratchet.

use super::*;

impl Downloader for WreqDownloader {
    fn fetch<'a>(&'a self, url: &'a Url) -> BoxFuture<'a, Result<FetchedPage, DownloadError>> {
        Box::pin(self.fetch_inner(url))
    }

    fn supports_interactions(&self) -> bool {
        false
    }

    fn memory_cost(&self) -> usize {
        WREQ_MEMORY_COST
    }
}
