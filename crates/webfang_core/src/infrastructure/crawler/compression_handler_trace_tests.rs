// Trace-capture tests for the bounded-decompression warn (#3509, S10):
// the size-limit branch of `read_bounded` must emit exactly one structured
// WARN identifying the limit and the observed length, and a successful
// decode must stay silent. Captured through the shared `LogBuffer` harness
// (`test_log_capture`), the same mechanism the wiremock retry suites use.
// Declared as a top-level sibling of `tests` (see the `#[path]` mod in
// `compression_handler.rs`) so the bounded-read fixtures are shared, not
// duplicated.
use super::tests::{decode_payload, encode_payload, patterned_bytes, BOUNDED_READ_FORMATS};
use super::*;
use crate::infrastructure::observability::test_log_capture::LogBuffer;

/// Every detected format hits the same `read_bounded` branch: the warn must
/// fire once per rejection, naming the limit (`limit_bytes`) and the decoded
/// length (`observed_bytes`), in English, before the `SizeLimitExceeded`
/// error is returned.
#[tokio::test]
async fn test_compression_size_limit_warn_present_for_every_format() {
    const MAX: usize = 64;
    let handler = CompressionHandler::with_max_size(MAX);
    for format in BOUNDED_READ_FORMATS {
        let (buffer, _guard) = LogBuffer::capture();
        let plain = patterned_bytes(MAX + 8);
        let encoded = encode_payload(format.clone(), &plain).await;
        let result = decode_payload(&handler, format.clone(), &encoded).await;
        assert!(
            matches!(&result, Err(CompressionError::SizeLimitExceeded(MAX))),
            "{format:?} must still be rejected with SizeLimitExceeded({MAX})"
        );
        let text = buffer.text();
        assert!(
            text.contains("decompression size limit exceeded"),
            "{format:?} limit hit must emit the size-limit WARN, captured: {text:?}"
        );
        assert!(
            text.contains(&format!("limit_bytes={MAX}")),
            "{format:?} WARN must identify the limit as limit_bytes={MAX}, captured: {text:?}"
        );
        assert!(
            text.contains("observed_bytes="),
            "{format:?} WARN must identify the observed length, captured: {text:?}"
        );
    }
}

/// A payload decoding under the limit produces no WARN at all: the size-limit
/// event belongs to the rejection path only.
#[tokio::test]
async fn test_compression_successful_decode_emits_no_size_limit_warn() {
    const MAX: usize = 64;
    let handler = CompressionHandler::with_max_size(MAX);
    for format in BOUNDED_READ_FORMATS {
        let (buffer, _guard) = LogBuffer::capture();
        let plain = patterned_bytes(MAX - 1);
        let encoded = encode_payload(format.clone(), &plain).await;
        let decoded = decode_payload(&handler, format.clone(), &encoded)
            .await
            .unwrap_or_else(|e| panic!("{format:?} under-limit payload must decode: {e:?}"));
        assert_eq!(decoded, plain);
        let text = buffer.text();
        assert!(
            !text.contains("decompression size limit exceeded"),
            "{format:?} successful decode must not emit the size-limit WARN, captured: {text:?}"
        );
    }
}
