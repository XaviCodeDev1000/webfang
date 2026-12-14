//! OptionsSpec — single source of truth for user-facing options (cli + mcp).
//!
//! Every user-facing option is described exactly once as declarative data:
//! identifiers, value kind, default, environment variable, numeric bounds,
//! help text, help heading, feature gate, and clap surface (long/short/
//! aliases). From this description the project derives, slice by slice:
//!
//! 1. clap argument definitions,
//! 2. JSON Schema for MCP tool input validation,
//! 3. shared validators with identical bounds.
//!
//! All five flag groups (`export`, `crawler`, `ai`, `obsidian`, `llm`) are
//! spec-driven, each mirroring its `cli::args` counterpart. The clap derive
//! stays in place as the parsing engine — byte-identical help/error output is
//! the acceptance bar — while its value parsers and the parity tests route
//! through the spec so bounds and messages have exactly one home.

/// Config-file surface derived from the spec entries (#3130).
pub mod config_file;
mod error;
mod types;
mod validation;

pub use config_file::{ConfigFileBinding, CONFIG_FILE_BINDINGS};
pub use error::{BoundError, BoxedBoundMessage, OptionSpecError, OwnedParseMessage};
pub use types::{DefaultValue, NumericPolicy, OptionSpec, ValueKind};
pub use validation::schema_object;

/// Export flag group: mirrors `cli::args::ExportArgs`.
pub mod export;

/// Crawler flag group: mirrors `cli::args::CrawlerArgs`.
pub mod crawler;

/// `Crawl-delay` opt-in (#3138 T2): its own module keeps the crawler group
/// file within its ratchet.
pub mod crawl_delay;

/// AI flag group: mirrors `cli::args::AiArgs`.
pub mod ai;

/// Obsidian flag group: mirrors `cli::args::ObsidianArgs`.
pub mod obsidian;

/// LLM provider flag group: mirrors `cli::args::LlmArgs`. Not gated by the
/// `ai` cargo feature — the remote provider port is always compiled.
pub mod llm;
#[cfg(test)]
#[path = "options_spec_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "options_spec_tests_schema.rs"]
mod tests_schema;
