//! Elastic ingestion pipeline tuning.
//!
//! Split out of `crawl_options/mod.rs` as a pure move: the parent module hit
//! the 500-line hard limit only in the merge (branch 500, main 498, union 502
//! — neither side over on its own). Both blocks below are byte-identical to
//! their text in the parent module at the merge base.

use std::path::PathBuf;

use crate::domain::config::ElasticOverrides;

/// Elastic ingestion pipeline tuning (hardware autotuning overrides).
#[derive(Debug, Clone, Default)]
pub struct IngestionTuning {
    /// Enable elastic ingestion pipeline.
    pub enabled: bool,
    /// CPU core override for the Rayon pool (None = auto-detect).
    pub cpu_cores: Option<usize>,
    /// RAM budget override in bytes (None = auto-detect).
    pub ram_budget_bytes: Option<u64>,
    /// SQLite database path override.
    pub db_path: Option<PathBuf>,
    /// Per-resource byte ceiling override.
    pub max_resource_bytes: Option<u64>,
    /// Write extracted vectors to a JSONL file (`<path>`) or stdout (`-`) for
    /// RAG pipelines. Backed by the dependency-free `StreamRepository` (no
    /// SQLite needed). Available in every build, including the core binary.
    pub output_vectors: Option<String>,
}

impl From<ElasticOverrides> for IngestionTuning {
    fn from(overrides: ElasticOverrides) -> Self {
        Self {
            enabled: true,
            cpu_cores: overrides.cpu_cores,
            ram_budget_bytes: overrides.ram_budget_bytes,
            db_path: overrides.db_path,
            max_resource_bytes: overrides.max_resource_bytes,
            output_vectors: None,
        }
    }
}
