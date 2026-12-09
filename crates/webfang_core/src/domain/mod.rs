//! Domain layer — Core business entities (puro, sin frameworks)
//!
//! Following Clean Architecture: no dependencies on infrastructure.
//! This layer contains the business logic that doesn't depend on external frameworks.
//!
//! # Module Structure
//!
//! - [`site`] — Site configuration (`CrawlerConfig`, `CrawlerConfigBuilder`)
//! - [`crawl_job`] — Crawl entities (`DiscoveredUrl`, `ContentType`)
//! - [`result`] — Crawl results (`CrawlResult`)
//! - [`error`] — Error types (`CrawlError`)
//! - [`pattern_matching`] — SSRF-safe URL pattern matching

use url::Url;

pub mod auth_source;
pub mod axtree_port;
pub mod body_cap;
pub mod cleaning_status;
pub mod clock;
pub mod config;
pub mod config_serde;
pub mod config_value;
pub mod console;
pub mod cpu_executor;
pub mod crawl_job;
pub mod crawler_entities;
pub mod credentials;
pub mod dom_inspector;
pub mod entities;
pub mod error;
pub mod exporter;
pub mod extraction_quality;
pub mod fingerprint_repository;
pub mod html_cleaner;
pub mod html_extraction;
pub mod http_config;
pub mod http_error;
pub mod http_port;
pub mod jar_scope;
pub mod js_strategy;
/// Credential store selection — the ONLY place that decides which
/// credential store backs the keyring on this platform and with which key
/// the credential is addressed (D20: the key must stay byte-identical to
/// the one `keyring` 3 used).
pub(crate) mod keyring_store;
pub mod link_extractor;
pub mod llm;
pub mod local_secret_store;
/// Per-provider network allowlist policy (B2). Config types and
/// validation; the dial-time verdict lives in `ssrf_guard`.
pub mod network_policy;
/// Typed 8-state page lifecycle (persisted enum + compile-time
/// typestate wrapper). See module docs for the legacy-encoding mapping.
pub mod page_state;
pub mod paths;
pub mod pattern_matching;
/// Pipeline stage definitions and scraped item types for the crawl pipeline.
pub mod pipeline_item;
pub mod ports;
pub mod post_load_wait;
pub mod profile;
/// Explicit per-provider forward proxy for AI egress: the
/// `[[proxies]]` catalog, the fail-closed validation of the proxy dial, and
/// the destination/proxy policy pair the guard consumes.
pub mod proxy_config;
pub mod repositories;
pub mod repository;
pub mod result;
pub mod session_port;
pub mod site;
pub mod ssrf_guard;
pub mod url_validation;
pub mod url_validator;
pub mod user_agent;
pub mod value_objects;
pub mod waf;

/// Downloader port — domain-owned trait for page fetching (inward only).
pub mod downloader_port;

/// Asset downloader factory port — domain-owned seam for building the batch
/// asset downloader, so `application` stops constructing the adapter concrete
/// (an allowlist-removal win, #994).
pub mod asset_downloader_factory;

/// Downloader factory port — domain-owned seam for building the strategy
/// fetch downloader, so `application` stops constructing infrastructure
/// concretes (domain-owned seam, #994).
pub mod downloader_factory;

/// Cookie bridge — domain-owned in-memory cookie jar over the downloader
/// DTOs, injected into CDP sessions (domain-owned, no infra import).
pub mod cookie_bridge;

/// Crawler port — SitemapConfig + pure helpers (domain-owned).
pub mod crawler_port;

/// Budget model: Global→Domain→Operation→Asset concurrency tiers,
/// canonical clamp, hardware-detector seam, and pure derivation fns.
pub mod budget;
pub mod content_processor;
pub mod embedding_port;
/// Shared excerpt byline-repair invariant (regex + whitespace), pure & IO-free.
pub(crate) mod excerpt_repair;
pub mod llm_port;
// Module docs live in `model_profile.rs`.
pub mod model_profile;
pub mod note_repository;
/// Single source of truth for user-facing options: declarative
/// specs that generate clap args, JSON Schema, and shared validators.
pub mod options_spec;
/// Persistence mode — unified control-plane for `--resume`/`--state-dir` and
/// `--checkpoint-interval`/`--no-checkpoint` (domain pure, no IO).
pub mod persistence;
/// Multi-provider AI configuration + registry (`ai-providers-design.md`).
/// Domain-only: declarative config and typed lookup, no I/O.
pub mod providers;
/// System RAM-usage probe port — domain-owned seam for autoscale-loop
/// reads so `application` stops importing `infrastructure::downloader`
/// (domain-owned, no infra import).
pub mod ram_probe_port;
/// Pure record state-transition machine: the quarantine and refusal
/// classification, and the EXPORTED→COMMITTED commit point shared with the
/// binding loom model. Pure — no filesystem, locks, clock, or tracing.
pub(crate) mod record_transition;
pub mod semantic_cleaner;
pub mod semantic_inspector;
pub mod text_chunker;
/// UTC timestamp helpers: the `jiff` types plus the exact wire bytes
/// `chrono` produced (migration `deps-chrono-jiff`).
pub mod timestamp;

// Re-exports for backward compatibility (crate::domain::X)
pub use clock::{Clock, MockClock, MockUtcClock, SystemClock, SystemUtcClock, UtcClock};
pub use config::{
    AssetNamingStrategy, AutotuningConfig, ConcurrencyConfig, ElasticOverrides, ExportFormat,
    OutputFormat, PipelineOutputFormat, ScraperConfig,
};
pub use content_processor::ContentProcessor;
pub use crawl_job::{ContentType, DiscoveredUrl};
pub use credentials::{AccessToken, ApiKey, CredentialStore, SecretCredential, SensitiveString};
pub use dom_inspector::{
    DomInspectorPort, DomStructureReport, ExtractResult, RepairFailureDiagnostic,
    SelectorDiagnostic, SelectorErrorKind, SelectorSuggestion,
};
pub use embedding_port::EmbeddingPort;
pub use note_repository::{
    IndexedNoteMeta, NoteChunkVector, NoteRepository, VaultNote, VaultNoteReader,
};
pub use semantic_inspector::{
    BoxFuture, SemanticContext, SemanticInspectorPort, SemanticMatch, TierSource,
};
pub use text_chunker::TextChunker;

pub use axtree_port::AxTreePort;
pub use cpu_executor::{CpuExecutorPort, ProcessedChunk};
pub use entities::{
    DocumentChunk, DocumentChunkExported, DocumentChunkUnvalidated, DocumentChunkValidated,
    DownloadedAsset, Draft, ExportState, Exported, ScrapedContent, Validated, ValidationError,
};
pub use error::{CrawlError, CrawlErrorCategory, DomainError};
pub use exporter::{ExportResult, Exporter, ExporterConfig};
pub use html_cleaner::clean_html;
pub use http_config::{HttpClientConfig, UnknownProfileError};
pub use http_error::{HttpError, HttpResult};
pub use http_port::{HttpClientPort, HttpResponse};
pub use jar_scope::JarScope;
pub use js_strategy::JsStrategy;
pub use link_extractor::{LinkExtractor, LinkProcessor};
pub use llm::validation::{validate_record, validate_schema, SchemaError};
pub use pattern_matching::{match_url_pattern, matches_pattern};
pub use persistence::{DomainRecords, RawRecord, RecordStoreError, RecordStorePort};
pub use pipeline_item::{FilterReason, PipelineStage, RejectReason, ScrapedItem, StageOutcome};
pub use ports::AssetDownloaderPort;
pub use post_load_wait::PostLoadWait;
pub use profile::{profile_from_name, valid_profile_names};
pub use repositories::CrawlResultRepository;
pub use repository::VectorRepository;
pub use result::CrawlResult;
pub use session_port::{SessionId, SessionPoolConfig, SessionPort};
pub use site::{CrawlerConfig, CrawlerConfigBuilder, DEFAULT_MAX_TRANSIENT_ATTEMPTS};
pub use url_validator::{StaticUrlValidator, UrlValidator, UrlValidatorTrait};
pub use user_agent::{UserAgentPool, UserAgentProvider};
pub use value_objects::{CorrelationId, Sha256Hex, ValidUrl};
pub use waf::{
    is_t2_blocking_status, set_waf_inspector, waf_inspector, EvidenceSource, InspectionContext,
    WafEvidence, WafInspectorPort, WafTier, WafVerdict,
};

pub use providers::{
    Capability, ModelProfileOverride, ModelProfileRegistry, ModelProfilesConfig, ProfileError,
    ProfileProvenance, ProviderConfig, ProviderKind, ProviderRegistry, ProvidersConfig,
    RegistryError,
};
// Re-exported next to the profile overrides above; `providers` only carries the
// config-file-facing half of the profile API.
pub use model_profile::{builtin_profiles, ModelProfile};

/// Compression types supported for sitemap parsing
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompressionType {
    /// No compression — raw, uncompressed content.
    None,
    /// gzip (RFC 1952) — common in HTTP Content-Encoding.
    Gzip,
    /// DEFLATE (RFC 1951) — raw deflate without zlib wrapper.
    Deflate,
    /// Brotli — modern high-ratio compression, used by CDNs.
    Brotli,
    /// Zstandard — modern compression balancing speed and ratio.
    Zstd,
}

/// Batch of URLs for paginated processing
#[derive(Debug, Clone)]
pub struct UrlBatch {
    /// URLs in this batch.
    pub urls: Vec<Url>,
    /// Zero-based batch index for ordering and progress tracking.
    pub batch_id: u32,
    /// `true` when additional batches follow; `false` for the final batch.
    pub has_more: bool,
}

/// Result of URL validation
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationResult {
    /// URL is valid and allowed.
    Valid,
    /// URL is invalid; `String` describes the reason.
    Invalid(String),
    /// URL is valid but must be redirected to the contained canonical URL.
    NeedsRedirect(Url),
}
