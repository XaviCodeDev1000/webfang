//! Body reading utilities with size caps
//!
//! Provides helpers to read HTTP response bodies with a maximum size limit
//! to prevent memory exhaustion from large or gzip-bomb responses.
//!
//! This domain-owned helper is the twin of
//! `infrastructure::downloader::wreq_downloader::read_body_capped` but returns
//! `HttpError` instead of `DownloadError` for use by the application HTTP
//! client. The two no longer mirror each other's charset parse: they share
//! `decode_by_content_type`, the ONE `Content-Type` charset decoder of the
//! crate, so they can never disagree about how a label is written (#3183).

use std::time::Instant;

use bytes::BytesMut;
use encoding_rs::{Encoding, UTF_8};
use futures::StreamExt;
use tracing::warn;
use wreq::header::HeaderMap;
use wreq::Response;

use crate::domain::error::cause::FetchPhase;
use crate::domain::error::mapping::http_failure;
use crate::domain::http_error::HttpError;

/// Decodes `body` with the charset label its `Content-Type` header carries,
/// falling back to UTF-8 (#3183).
///
/// The ONE charset decoder of the crate: both bounded body readers call it, so
/// neither can silently keep a private parse. A server writes the parameter the
/// way it likes — `charset=utf-8`, `Charset=Windows-1252`,
/// `charset = windows-1252`, `charset="windows-1252"` — and every one of those
/// shapes resolves instead of falling back to UTF-8 and exporting mojibake.
///
/// `headers` MUST be read BEFORE the body stream is taken: a consumed response
/// no longer exposes them.
pub(crate) fn decode_by_content_type(headers: &HeaderMap, body: &[u8]) -> String {
    let (text, _, _) = charset_label(headers)
        .and_then(|label| Encoding::for_label(label.as_bytes()))
        .unwrap_or(UTF_8)
        .decode(body);
    text.into_owned()
}

/// The first non-empty `charset` parameter of the `Content-Type` header,
/// lowercased.
///
/// Parameter names match case-insensitively, the value may be quoted and may
/// carry spaces around the `=`; the first match wins, so a later parameter
/// never overrides an earlier one.
fn charset_label(headers: &HeaderMap) -> Option<String> {
    headers
        .get(wreq::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| {
            value.split(';').find_map(|parameter| {
                let (name, value) = parameter.split_once('=')?;
                if !name.trim().eq_ignore_ascii_case("charset") {
                    return None;
                }
                let label = value.trim().trim_matches('"').trim();
                if label.is_empty() {
                    return None;
                }
                Some(label.to_ascii_lowercase())
            })
        })
}

/// Reads the response body as a string with a size cap.
///
/// The body is read as a stream of bytes, accumulating until either:
/// - The stream ends successfully, or
/// - The accumulated size exceeds `limit`, at which point reading is
///   aborted and an `HttpError::BodyTooLarge` is returned.
///
/// The charset comes from the `Content-Type` header, resolved by the
/// crate's one `decode_by_content_type` helper, with UTF-8 as fallback.
///
/// # Arguments
///
/// * `response` - The HTTP response to read
/// * `limit` - Maximum number of bytes to read (decompressed size)
///
/// # Returns
///
/// The response body as a string, or an `HttpError` if the body is too
/// large or if there was an error reading the stream or decoding the bytes.
pub async fn read_body_capped(response: Response, limit: u64) -> Result<String, HttpError> {
    // Headers are only reachable until `bytes_stream()` consumes the response,
    // so the map is kept and handed to the shared decoder afterwards.
    let headers = response.headers().clone();

    // #2859: a body-stream failure is transport, not request construction.
    // The host is read before the response is consumed; the phase decides that
    // a timeout here is a read deadline, so the start instant is only carried
    // by the seam and never used to refine a connect cause.
    let host = response.uri().host().map(str::to_owned);
    let body_read_started = Instant::now();
    let mut stream = response.bytes_stream();
    let mut buf = BytesMut::new();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk
            .map_err(|e| http_failure(e, FetchPhase::Body, host.as_deref(), body_read_started))?;
        if buf.len().saturating_add(chunk.len()) as u64 > limit {
            // The outer fetch span already carries the URL; the event only
            // needs the machine-readable cap facts.
            warn!(
                limit = limit,
                "response body exceeded the page size cap; aborting read"
            );
            return Err(HttpError::BodyTooLarge { limit });
        }
        buf.extend_from_slice(&chunk);
    }

    Ok(decode_by_content_type(&headers, &buf))
}

/// Reads the response body as a string, TRUNCATING to `limit` bytes.
///
/// The protocol twin of [`read_body_capped`] with the opposite cap
/// semantics (D4, #3137): where the page path must fail loudly when a body
/// exceeds the cap, some consumers — robots.txt is the first (RFC 9309
/// §2.5: parse at least 500 KiB; Google ignores content past the size
/// limit) — must parse the PREFIX of an oversized body instead of
/// discarding it. The asymmetry is protocol, not an oversight: do not
/// unify the two.
///
/// When the accumulated size reaches `limit`, reading STOPS (the stream is
/// dropped, closing the connection) and the decoded prefix is returned with
/// `true`. Stream and decode errors still fail.
///
/// # Arguments
///
/// * `response` - The HTTP response to read
/// * `limit` - Maximum number of bytes kept (decompressed size)
///
/// # Returns
///
/// The (possibly truncated) body as a string plus whether the body was cut
/// at the cap, or an `HttpError` if reading the stream or decoding failed.
pub async fn read_body_prefix(response: Response, limit: u64) -> Result<(String, bool), HttpError> {
    // Same reason as `read_body_capped`: keep the headers for the decoder.
    let headers = response.headers().clone();

    // Same transport classification as `read_body_capped` (#2859): a
    // body-stream failure is transport, and the host is read before the
    // response is consumed.
    let host = response.uri().host().map(str::to_owned);
    let body_read_started = Instant::now();
    let mut stream = response.bytes_stream();
    let mut buf = BytesMut::new();
    let mut truncated = false;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk
            .map_err(|e| http_failure(e, FetchPhase::Body, host.as_deref(), body_read_started))?;
        if buf.len().saturating_add(chunk.len()) as u64 > limit {
            truncated = true;
            break;
        }
        buf.extend_from_slice(&chunk);
    }

    Ok((decode_by_content_type(&headers, &buf), truncated))
}
