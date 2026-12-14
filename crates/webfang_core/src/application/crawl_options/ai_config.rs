//! [`AiConfig`], kept in its own module so the crawl-options hub stays within
//! its file-size ratchet.

/// AI semantic-cleaning configuration, grouped from the AI CLI flags.
///
/// Source is CLI ONLY this phase (`preflight.rs`/TUI untouched).
#[derive(Debug, Clone, PartialEq)]
pub struct AiConfig {
    /// Relevance threshold for AI semantic filtering (0.0-1.0).
    pub threshold: f32,
    /// Maximum characters per chunk for AI processing (the chunk-rejection
    /// guard, not a context-window setting).
    pub max_chars: usize,
    /// Reject every embeddings provider (remote or loopback) with exit 78.
    ///
    /// No local model since 3.0.0: the flag gates the semantic-cleaning
    /// providers only, not the crawler's network (#2166).
    pub offline: bool,
    /// `--strict-clean-ai` (T6, issue #3117): ANY degraded page fails the run
    /// with exit 78 instead of exporting the raw fallback. `false` keeps
    /// today's all-or-nothing behaviour as the compatibility contract.
    pub strict_clean_ai: bool,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            threshold: 0.3,
            max_chars: crate::domain::options_spec::ai::DEFAULT_MAX_CHARS,
            offline: false,
            strict_clean_ai: false,
        }
    }
}
