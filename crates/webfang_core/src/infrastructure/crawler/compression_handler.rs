//! Compression Handler Module
//!
//! Multi-format compression detection and decompression for sitemap processing.
//! Supports automatic detection of gzip, zstd and brotli. The deflate
//! wrapper is retained but unreachable today: detection never yields
//! deflate, and `decompress_formats` is private and only receives formats
//! produced by detection.
//!
//! Detection policy (#757): **magic bytes are the sovereign truth** for
//! snifable formats (gzip, zstd). The URL extension is only a fallback hint
//! for formats that cannot be sniffed (brotli). A `.gz`/`.gzip`/`.zst` URL
//! whose payload has no magic bytes passes through untouched: either the HTTP
//! transport (`wreq`, built with `.gzip(true)`) already decoded the
//! `Content-Encoding` — and strips that header afterwards — or the extension
//! was lying. Decompressing anyway would double-decode valid XML.

use crate::domain::CompressionType;
use async_compression::tokio::bufread::{BrotliDecoder, DeflateDecoder, GzipDecoder, ZstdDecoder};
use std::io::Cursor;
use tokio::io::{AsyncRead, AsyncReadExt, BufReader};

/// Errors that can occur during compression handling
#[derive(Debug, thiserror::Error)]
pub(crate) enum CompressionError {
    #[error("decompression failed: {0}")]
    DecompressionFailed(String),
    #[error("size limit exceeded: {0} bytes")]
    SizeLimitExceeded(usize),
}

/// Result type for compression operations
pub(crate) type Result<T> = std::result::Result<T, CompressionError>;

/// Handles multi-format compression detection and decompression
pub struct CompressionHandler {
    max_decompressed_size: usize,
}

impl CompressionHandler {
    /// Create new compression handler with default settings
    pub fn new() -> Self {
        Self {
            max_decompressed_size: 100 * 1024 * 1024, // 100MB
        }
    }

    /// Create compression handler with custom max decompressed size
    pub fn with_max_size(max_decompressed_size: usize) -> Self {
        Self {
            max_decompressed_size,
        }
    }

    /// Detect compression format from content and URL
    ///
    /// Magic bytes are the sovereign truth for snifable formats (gzip, zstd):
    /// if the payload carries them, the matching decoder is returned. The URL
    /// extension is only a fallback hint for formats that cannot be sniffed
    /// (brotli).
    ///
    /// A `.gz`/`.gzip`/`.zst` URL whose payload has no magic bytes produces an
    /// **empty** result (pass-through): either the HTTP transport (`wreq`)
    /// already decoded the `Content-Encoding` — it strips that header after
    /// decoding — or the extension was lying. Decompressing anyway would
    /// double-decode valid XML (#757).
    pub fn detect_compression(content: &[u8], url: &str) -> Vec<CompressionType> {
        let mut formats = Vec::new();

        // 1. Magic bytes: sovereign truth for snifable formats.
        if content.len() >= 2 {
            // Gzip magic: 0x1f 0x8b
            if content[0] == 0x1f && content[1] == 0x8b {
                formats.push(CompressionType::Gzip);
            }
            // Zstd magic: 0x28 0xb5 0x2f 0xfd or 0x37 0xa4 0x30 0xec
            if content.len() >= 4
                && ((content[0] == 0x28
                    && content[1] == 0xb5
                    && content[2] == 0x2f
                    && content[3] == 0xfd)
                    || (content[0] == 0x37
                        && content[1] == 0xa4
                        && content[2] == 0x30
                        && content[3] == 0xec))
            {
                formats.push(CompressionType::Zstd);
            }
        }

        // 2. Extension as hint ONLY when magic bytes did not decide.
        let url_lower = url.to_lowercase();
        if formats.is_empty() && url_lower.ends_with(".br") {
            formats.push(CompressionType::Brotli);
        } else if !formats.is_empty() {
            tracing::debug!(
                url = %url,
                detected = ?formats,
                "compression detected by magic bytes"
            );
        } else if url_lower.ends_with(".gz")
            || url_lower.ends_with(".gzip")
            || url_lower.ends_with(".zst")
        {
            // #757 guard: transport already decoded or lying extension —
            // pass through untouched.
            tracing::debug!(
                url = %url,
                "compression hint ignored: no magic bytes (body already decompressed by transport)"
            );
        }

        formats
    }

    /// Detect compression format and decompress content
    ///
    /// Consumes the input buffer: when no compression is detected the same
    /// allocation is returned unchanged (moved through, zero-copy, #1822);
    /// otherwise the returned buffer is the decompressed payload and the
    /// compressed input drops at scope end.
    ///
    /// Some servers double-encode `.gz` sitemaps (gzip-of-gzip): after
    /// stripping the first layer the payload still carries compression magic
    /// bytes. Re-sniff once and decompress at most ONE additional layer
    /// (2 total, never a loop) so double-encoded sitemaps parse instead of
    /// feeding the second gzip layer to the XML parser. During decompression
    /// itself the compressed input and the decompressed output coexist
    /// transiently — inherent to the bounded two-layer design (#757); both
    /// sides are capped.
    pub(crate) async fn detect_and_decompress(
        &self,
        content: Vec<u8>,
        url: &str,
    ) -> Result<Vec<u8>> {
        let formats = Self::detect_compression(&content, url);

        if formats.is_empty() {
            // No compression detected: hand the input buffer back unchanged,
            // no copy.
            return Ok(content);
        }

        let mut decompressed = self.decompress_formats(&content, &formats).await?;

        // Bounded second layer: re-sniff the decompressed payload once.
        let nested_formats = Self::detect_compression(&decompressed, url);
        if !nested_formats.is_empty() {
            tracing::debug!(
                url = %url,
                detected = ?nested_formats,
                "nested compression layer detected, decompressing once more"
            );
            decompressed = self
                .decompress_formats(&decompressed, &nested_formats)
                .await?;
        }

        // The compressed input drops at scope end; only the decompressed
        // output is returned, so the caller never holds two body buffers
        // (#1822).
        Ok(decompressed)
    }

    /// Decompress `content` trying each detected format in order — fail closed
    /// on error.
    async fn decompress_formats(
        &self,
        content: &[u8],
        formats: &[CompressionType],
    ) -> Result<Vec<u8>> {
        // Try each detected format in order - fail closed on error
        for format in formats {
            match format {
                CompressionType::Gzip => {
                    return self.decompress_gzip(content).await;
                },
                CompressionType::Deflate => {
                    return self.decompress_deflate(content).await;
                },
                CompressionType::Brotli => {
                    return self.decompress_brotli(content).await;
                },
                CompressionType::Zstd => {
                    return self.decompress_zstd(content).await;
                },
                CompressionType::None => {},
            }
        }

        // No supported compression format found
        Ok(content.to_vec())
    }

    // Bounded read shared by every decoder (#3482): `take(max)` caps the
    // read, so the `>=` check below is the only overflow signal — a payload
    // decompressing to exactly `max` bytes is rejected. The two halves are
    // one contract; changing either alone would silently disable the limit.
    async fn read_bounded<R>(&self, decoder: R) -> Result<Vec<u8>>
    where
        R: AsyncRead + Unpin,
    {
        let mut decompressed = Vec::new();

        let mut limited = decoder.take(self.max_decompressed_size as u64);
        limited
            .read_to_end(&mut decompressed)
            .await
            .map_err(|e| CompressionError::DecompressionFailed(e.to_string()))?;

        if decompressed.len() >= self.max_decompressed_size {
            // #3509: the silent rejection was invisible to operators — a
            // legitimate-looking feed that decompresses past the cap looked
            // exactly like a network failure. One warn here covers all four
            // formats, every decoder delegates to `read_bounded`.
            tracing::warn!(
                limit_bytes = self.max_decompressed_size,
                observed_bytes = decompressed.len(),
                "decompression size limit exceeded"
            );
            return Err(CompressionError::SizeLimitExceeded(
                self.max_decompressed_size,
            ));
        }

        Ok(decompressed)
    }

    async fn decompress_gzip(&self, content: &[u8]) -> Result<Vec<u8>> {
        let reader = BufReader::new(Cursor::new(content));
        let decoder = GzipDecoder::new(reader);
        self.read_bounded(decoder).await
    }

    async fn decompress_deflate(&self, content: &[u8]) -> Result<Vec<u8>> {
        let reader = BufReader::new(Cursor::new(content));
        let decoder = DeflateDecoder::new(reader);
        self.read_bounded(decoder).await
    }

    async fn decompress_brotli(&self, content: &[u8]) -> Result<Vec<u8>> {
        let reader = BufReader::new(Cursor::new(content));
        let decoder = BrotliDecoder::new(reader);
        self.read_bounded(decoder).await
    }

    async fn decompress_zstd(&self, content: &[u8]) -> Result<Vec<u8>> {
        let reader = BufReader::new(Cursor::new(content));
        let decoder = ZstdDecoder::new(reader);
        self.read_bounded(decoder).await
    }
}

impl Default for CompressionHandler {
    fn default() -> Self {
        Self::new()
    }
}

// Trace-capture child of the bounded-read suite (#3509 S10): declared as a
// top-level sibling of `tests` so the fixtures below are shared, not
// duplicated. Tests here assert on the emitted WARN, not on decode results.
#[cfg(test)]
#[path = "compression_handler_trace_tests.rs"]
mod trace_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_detect_gzip_by_extension_is_now_hint() {
        // #757: a `.gz` URL whose payload lacks gzip magic bytes must NOT be
        // decompressed — transport already decoded it (or the URL lies).
        let url = "https://example.com/sitemap.xml.gz";

        // CASE C: plain content behind a .gz URL -> pass-through (empty).
        let plain = b"<?xml version=\"1.0\"?><urlset/>";
        let formats = CompressionHandler::detect_compression(plain, url);
        assert!(
            formats.is_empty(),
            "plain content with .gz URL must pass through, got: {formats:?}"
        );

        // CASE B: real gzip magic behind a .gz URL -> still detected via magic
        // bytes, regardless of the extension hint.
        let gzip_content = [0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00];
        let formats = CompressionHandler::detect_compression(&gzip_content, url);
        assert_eq!(formats, vec![CompressionType::Gzip]);
    }

    #[test]
    fn test_detect_gzip_by_magic() {
        let url = "https://example.com/sitemap.xml";
        let content = &[0x1f, 0x8b, b'f', b'a', b'k', b'e'];
        let formats = CompressionHandler::detect_compression(content, url);
        assert!(formats.contains(&CompressionType::Gzip));
    }

    #[test]
    fn test_detect_zstd_by_magic() {
        // Zstd magic wins even for a misleading non-compressed URL.
        let url = "https://example.com/data.bin";
        let content = [0x28, 0xb5, 0x2f, 0xfd, 0x00, 0x00];
        let formats = CompressionHandler::detect_compression(&content, url);
        assert_eq!(formats, vec![CompressionType::Zstd]);
    }

    #[test]
    fn test_detect_zstd_extension_without_magic_passes_through() {
        // #757 guard applies to .zst too: no magic bytes -> no decompression.
        let url = "https://example.com/sitemap.xml.zst";
        let plain = b"<urlset/>";
        let formats = CompressionHandler::detect_compression(plain, url);
        assert!(formats.is_empty());
    }

    #[test]
    fn test_detect_brotli_extension_hint_when_not_snifable() {
        // Brotli has no magic bytes; the .br extension remains the hint and
        // stays fail-closed (decoding errors propagate).
        let url = "https://example.com/sitemap.xml.br";
        let content = b"brotli has no magic prefix";
        let formats = CompressionHandler::detect_compression(content, url);
        assert_eq!(formats, vec![CompressionType::Brotli]);
    }

    #[test]
    fn test_detect_compression_uppercase_extension() {
        // Extension matching is case-insensitive.
        let url = "https://example.com/sitemap.xml.BR";
        let content = b"payload";
        let formats = CompressionHandler::detect_compression(content, url);
        assert_eq!(formats, vec![CompressionType::Brotli]);
    }

    #[tokio::test]
    async fn test_detect_and_decompress_uncompressed() {
        let handler = CompressionHandler::new();
        let content: Vec<u8> = b"<xml>test</xml>".to_vec();
        let ptr = content.as_ptr();

        let result = handler
            .detect_and_decompress(content, "https://example.com/sitemap.xml")
            .await;
        assert!(result.is_ok());
        let decompressed = result.unwrap();
        // #1822: the no-compression path must hand the SAME allocation back
        // (moved through unchanged), never allocate a redundant full copy.
        assert!(
            decompressed.as_ptr() == ptr,
            "uncompressed input must be returned as the same allocation"
        );
        assert_eq!(decompressed.as_slice(), b"<xml>test</xml>");
    }

    #[test]
    fn test_detect_multiple_formats() {
        let url = "https://example.com/sitemap.xml.gz";
        let content = &[0x1f, 0x8b, b'g', b'z', b'i', b'p']; // Gzip magic
        let formats = CompressionHandler::detect_compression(content, url);
        assert_eq!(formats.len(), 1); // Should only include Gzip once
        assert!(formats.contains(&CompressionType::Gzip));
    }

    #[test]
    fn test_detect_no_compression() {
        let url = "https://example.com/sitemap.xml";
        let content = b"<xml>no compression</xml>";
        let formats = CompressionHandler::detect_compression(content, url);
        assert!(formats.is_empty());
    }

    // --- Bounded-read characterization (#3482) -------------------------------
    //
    // These tests pin the current `take(max)` + `len >= max` contract on the
    // ORIGINAL code, calling the private wrappers directly (detection is not
    // part of what is pinned). `take(max)` caps the read at `max` bytes, so
    // `>=` is the only overflow signal: exactly `max` decompressed bytes is
    // rejected, and accepted payloads are at most `max - 1` bytes.

    pub(super) fn patterned_bytes(n: usize) -> Vec<u8> {
        // Non-uniform pattern: a truncated decode differs in content, not
        // only in length, so byte equality below catches silent truncation.
        (0..n).map(|i| ((i * 37 + 11) % 251) as u8).collect()
    }

    pub(super) async fn encode_payload(format: CompressionType, data: &[u8]) -> Vec<u8> {
        use async_compression::tokio::bufread::{
            BrotliEncoder, DeflateEncoder, GzipEncoder, ZstdEncoder,
        };
        use tokio::io::{AsyncReadExt, BufReader};

        let reader = BufReader::new(Cursor::new(data));
        let mut out = Vec::new();
        match format {
            CompressionType::Gzip => GzipEncoder::new(reader)
                .read_to_end(&mut out)
                .await
                .expect("gzip encode in test"),
            CompressionType::Deflate => DeflateEncoder::new(reader)
                .read_to_end(&mut out)
                .await
                .expect("deflate encode in test"),
            CompressionType::Brotli => BrotliEncoder::new(reader)
                .read_to_end(&mut out)
                .await
                .expect("brotli encode in test"),
            CompressionType::Zstd => ZstdEncoder::new(reader)
                .read_to_end(&mut out)
                .await
                .expect("zstd encode in test"),
            CompressionType::None => unreachable!("None has no encoder"),
        };
        out
    }

    pub(super) async fn decode_payload(
        handler: &CompressionHandler,
        format: CompressionType,
        content: &[u8],
    ) -> std::result::Result<Vec<u8>, CompressionError> {
        match format {
            CompressionType::Gzip => handler.decompress_gzip(content).await,
            CompressionType::Deflate => handler.decompress_deflate(content).await,
            CompressionType::Brotli => handler.decompress_brotli(content).await,
            CompressionType::Zstd => handler.decompress_zstd(content).await,
            CompressionType::None => unreachable!("None is not decoded by a wrapper"),
        }
    }

    pub(super) const BOUNDED_READ_FORMATS: [CompressionType; 4] = [
        CompressionType::Gzip,
        CompressionType::Deflate,
        CompressionType::Brotli,
        CompressionType::Zstd,
    ];

    #[tokio::test]
    async fn test_bounded_read_pins_exact_size_boundary() {
        const MAX: usize = 64;
        let handler = CompressionHandler::with_max_size(MAX);
        for format in BOUNDED_READ_FORMATS {
            for plain_len in [MAX - 1, MAX, MAX + 8] {
                let plain = patterned_bytes(plain_len);
                let encoded = encode_payload(format.clone(), &plain).await;
                let result = decode_payload(&handler, format.clone(), &encoded).await;
                if plain_len < MAX {
                    let decoded = result.unwrap_or_else(|e| {
                        panic!("{format:?} payload of {plain_len} bytes must decode: {e:?}")
                    });
                    assert_eq!(
                        decoded, plain,
                        "{format:?} payload of {plain_len} bytes must round-trip exactly"
                    );
                } else {
                    assert!(
                        matches!(&result, Err(CompressionError::SizeLimitExceeded(MAX))),
                        "{format:?} payload of {plain_len} bytes must be rejected \
                         with SizeLimitExceeded({MAX}), got {result:?}"
                    );
                }
            }
        }
    }

    #[tokio::test]
    async fn test_bounded_read_rejects_truncated_streams() {
        const MAX: usize = 64;
        let handler = CompressionHandler::with_max_size(MAX);
        for format in BOUNDED_READ_FORMATS {
            let plain = patterned_bytes(32);
            let mut encoded = encode_payload(format.clone(), &plain).await;
            // Valid header, cut stream: the decoder must fail, never yield a
            // partial payload as Ok.
            encoded.truncate(encoded.len() / 2);
            let result = decode_payload(&handler, format.clone(), &encoded).await;
            assert!(
                matches!(&result, Err(CompressionError::DecompressionFailed(_))),
                "{format:?} truncated stream must yield DecompressionFailed, got {result:?}"
            );
        }
    }
}
