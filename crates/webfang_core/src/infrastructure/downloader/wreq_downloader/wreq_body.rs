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

use crate::domain::body_cap::decode_by_content_type;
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

        // Headers are only reachable until the body is consumed, so the map is
        // kept and handed to the shared decoder — the ONE charset reader of the
        // crate, which `domain::body_cap` uses too (#3183).
        let headers = response.headers().clone();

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

        Ok(decode_by_content_type(&headers, &buf))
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
    /// the Content-Type charset param wins — resolved by the crate's one
    /// `decode_by_content_type` helper, never by a label match of this module's
    /// own — with UTF-8 as fallback.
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

    /// The WAF phase-2 snippet read `fetch_inner` consumes (#3469): a
    /// read that fails mid-body leaves through the ONE existing
    /// representation for a request that never completed — a
    /// `transport_error` attempt outcome carrying the observed status,
    /// with the read error returned unchanged to the caller. Exiting
    /// without the outcome left the request unclassified, breaking the
    /// exactly-once classification the outcome matrix pins. Lives here
    /// so the grandfathered ladder file does not grow for it.
    pub(super) async fn read_waf_snippet(
        &self,
        response: wreq::Response,
        url: &Url,
        attempt: u32,
        status: u16,
    ) -> Result<String, DownloadError> {
        match self.read_body_snippet(response).await {
            Ok(snippet) => Ok(snippet),
            Err(e) => {
                self.log_attempt_outcome(url, attempt, Some(status), "transport_error", false);
                Err(e)
            },
        }
    }
}

#[cfg(test)]
mod charset_label_sites {
    use super::*;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    /// The body in windows-1252: `0x93`/`0x94` are the curly quotes and `0x80`
    /// the euro sign — bytes UTF-8 cannot decode, so a reader that misses the
    /// label renders `\u{fffd}` where those glyphs belong.
    const BODY_WINDOWS_1252: &[u8] = b"<p>\x93quoted\x94 \x80 and caf\xe9</p>";
    /// [`BODY_WINDOWS_1252`] decoded, which is what both sites must return.
    const BODY_WINDOWS_1252_TEXT: &str = "<p>\u{201c}quoted\u{201d} \u{20ac} and caf\u{e9}</p>";

    /// Fetch `body` from a fresh mock server that labels it `content_type`.
    ///
    /// The server is handed back with the response: dropping it would kill the
    /// body stream the reader is about to consume.
    async fn labelled_body(content_type: &str, body: &[u8]) -> (MockServer, wreq::Response) {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_bytes(body.to_vec())
                    .insert_header("Content-Type", content_type),
            )
            .mount(&server)
            .await;
        let client = Client::builder().build().expect("test client builds");
        let response = client
            .get(server.uri())
            .send()
            .await
            .expect("mock response");
        (server, response)
    }

    /// Read `response` through the downloader site — the path the page fetch and
    /// the WAF sniff both take.
    async fn read_through_downloader(response: wreq::Response) -> String {
        super::test_support::test_downloader()
            .read_body_bounded(response, 1 << 20, BoundedRead::Abort)
            .await
            .expect("the bounded read must succeed")
    }

    /// #3183 S4, domain site: `domain::body_cap::read_body_capped` resolves the
    /// label through the shared decoder. Its deleted local parser matched the
    /// literal `charset=` prefix, so this label missed and the body decoded as
    /// UTF-8 — a site that keeps its own parser fails exactly here.
    #[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
    #[tokio::test]
    async fn the_domain_reader_resolves_a_mis_cased_label() {
        let (_server, response) =
            labelled_body("text/html; Charset=Windows-1252", BODY_WINDOWS_1252).await;
        let text = crate::domain::body_cap::read_body_capped(response, 1 << 20)
            .await
            .expect("the capped read must succeed");
        assert_eq!(
            text, BODY_WINDOWS_1252_TEXT,
            "the domain reader must decode the label the way servers write it"
        );
    }

    /// #3183 S4, downloader site: `WreqDownloader::read_body_bounded` resolves
    /// the label through the same decoder. Its deleted local parser matched the
    /// literal `charset=` prefix too, so this label missed and the body decoded
    /// as UTF-8 — a site that keeps its own parser fails exactly here.
    #[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
    #[tokio::test]
    async fn the_downloader_reader_resolves_a_mis_spaced_label() {
        let (_server, response) =
            labelled_body("text/html;charset = windows-1252", BODY_WINDOWS_1252).await;
        assert_eq!(
            read_through_downloader(response).await,
            BODY_WINDOWS_1252_TEXT,
            "the downloader reader must decode the label the way servers write it"
        );
    }

    /// A label `encoding_rs` cannot resolve keeps today's UTF-8 fallback: the
    /// tolerant parse widens which labels RESOLVE, it never turns an unknown
    /// one into an error or into a different fallback.
    #[cfg_attr(miri, ignore = "btls-sys FFI (wreq Client) not supported by Miri")]
    #[tokio::test]
    async fn an_unresolvable_label_falls_back_to_utf8() {
        let (_server, response) =
            labelled_body("text/html; charset=x-bogus-9", b"caf\xc3\xa9").await;
        assert_eq!(
            read_through_downloader(response).await,
            "caf\u{e9}",
            "an unknown label must still fall back to UTF-8"
        );
    }
}
