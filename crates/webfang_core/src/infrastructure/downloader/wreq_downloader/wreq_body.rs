//! The bounded body-read entry points of [`WreqDownloader`](super::WreqDownloader).
//! Their own module so the downloader stays under its grandfathered size.

use super::*;

/// Bytes of a non-2xx response body read for WAF challenge inspection (F-11).
///
/// Bounded on purpose: this read happens on every failing attempt of every crawl, so
/// the cost is failures × attempts × this number. Cloudflare, Akamai and DataDome
/// challenge documents keep their marker prose ("Just a moment…", "Checking your
/// browser", the `cf_chl_*` script prelude) inside the first few KiB, and every T1
/// signature the engine knows is a substring match — so 8 KiB captures all of them
/// while a pathological error page cannot be buffered per attempt. Deliberately far
/// below `max_page_bytes`: this is evidence, not content.
pub(super) const WAF_SNIFF_MAX_BYTES: u64 = 8 * 1024;

/// What to do when a bounded body read reaches its ceiling.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum BoundedRead {
    /// Abort with [`DownloadError::BodyTooLarge`] — the page path, where the operator
    /// configured a hard size cap (FIX-1, #1231 F-12).
    Abort,
    /// Keep the prefix and stop pulling the stream — the WAF sniff path (F-11), where a
    /// body longer than the budget is normal and the prefix is all the evidence needs.
    Truncate,
}

use crate::domain::error::cause::FetchPhase;
use crate::domain::error::mapping::with_cause;

impl WreqDownloader {
    /// Shared bounded body reader — the one place that streams, caps, decodes and
    /// consumes a `wreq::Response`. Both the page path and the WAF sniff path route
    /// through it so a fix to one cannot silently miss the other (F-11).
    ///
    /// `on_overflow` selects the only behavioural difference between them.
    /// Lives here next to its two entry points: this module is the body-read
    /// seam of the downloader.
    pub(super) async fn read_body_bounded(
        &self,
        response: wreq::Response,
        limit: u64,
        on_overflow: BoundedRead,
    ) -> Result<String, DownloadError> {
        use futures::StreamExt;

        // Charset from Content-Type BEFORE the body is consumed (headers stay
        // readable until the body stream is taken).
        let content_type = response
            .headers()
            .get(wreq::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| {
                value.split(';').find_map(|part| {
                    let part = part.trim();
                    part.strip_prefix("charset=")
                        .map(|c| c.trim_matches('"').trim().to_ascii_lowercase())
                })
            })
            .unwrap_or_else(|| "utf-8".to_string());

        let limit_len = usize::try_from(limit).unwrap_or(usize::MAX);
        let mut stream = response.bytes_stream();
        let mut buf = bytes::BytesMut::new();
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.map_err(DownloadError::from)?;
            if buf.len().saturating_add(chunk.len()) > limit_len {
                match on_overflow {
                    BoundedRead::Abort => {
                        // The outer fetch span already carries the URL; the event only
                        // needs the machine-readable cap facts.
                        warn!(
                            limit = limit,
                            "response body exceeded the page size cap; aborting read"
                        );
                        return Err(DownloadError::BodyTooLarge { limit });
                    },
                    BoundedRead::Truncate => {
                        // Keep the prefix that fits and stop pulling the stream: the rest
                        // of the body is never read, so an oversized error page costs at
                        // most the sniff budget.
                        buf.extend_from_slice(&chunk[..limit_len.saturating_sub(buf.len())]);
                        break;
                    },
                }
            }
            buf.extend_from_slice(&chunk);
        }

        let (text, _, _) = encoding_rs::Encoding::for_label(content_type.as_bytes())
            .unwrap_or(encoding_rs::UTF_8)
            .decode(&buf);
        Ok(text.into_owned())
    }

    /// Read the response body with a HARD cap on the decompressed byte count
    /// (FIX-1, #1231 F-12).
    ///
    /// Replaces the unbounded `response.text()`: the body is consumed as a
    /// stream of already-decompressed chunks and the read aborts as soon as
    /// the accumulated size exceeds the configured `max_page_bytes`, so
    /// memory stays bounded at ~cap + one chunk regardless of the wire
    /// content (the audit's gzip bomb inflated 60 MB from a tiny
    /// Content-Length). Charset handling mirrors wreq's `text_with_charset`:
    /// the Content-Type charset param wins, UTF-8 as fallback.
    pub(super) async fn read_body_capped(
        &self,
        response: wreq::Response,
    ) -> Result<String, DownloadError> {
        self.read_body_bounded(response, self.max_page_bytes, BoundedRead::Abort)
            .await
            // #2784: the BODY phase — a timeout here is a READ timeout.
            .map_err(|error| with_cause(error, FetchPhase::Body))
    }

    /// Read at most [`WAF_SNIFF_MAX_BYTES`] of a response body for challenge
    /// inspection (F-11).
    ///
    /// Truncates rather than failing: unlike a page fetch, exceeding the budget here is
    /// the expected case — the caller only wants the prefix that carries marker prose.
    pub(super) async fn read_body_snippet(
        &self,
        response: wreq::Response,
    ) -> Result<String, DownloadError> {
        self.read_body_bounded(response, WAF_SNIFF_MAX_BYTES, BoundedRead::Truncate)
            .await
    }
}
