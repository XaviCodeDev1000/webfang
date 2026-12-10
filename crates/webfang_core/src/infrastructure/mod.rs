//! Infrastructure layer — External implementations (HTTP, FS, converters)
//!
//! This layer contains the technical implementations of external concerns:
//! - HTTP client creation
//! - Web scraping (Readability, fallback)
//! - Content conversion (HTML to Markdown, syntax highlighting)
//! - File I/O (saving results, frontmatter generation)
//! - Web crawling (FASE 1)
//! - Export pipeline (JSONL) (FASE 1)
//!
//! Following Clean Architecture: infrastructure depends on domain, not vice versa.

pub mod converter;
pub mod crawler;
pub mod downloader;
pub mod error;
pub mod export;
// No-op fingerprint repository — always compiled, no deps (#792 Slice B).
pub mod fingerprint;
pub mod http;
pub mod llm;
pub mod network;
pub mod observability;
pub mod obsidian;
pub mod output;
// Platform-specific process plumbing: the process-wide Windows console-event
// source and the UTF-8 console code page (#1808 — XP-S-02 / XP-K-03).
pub mod platform;
// Shared Retry-After classification for the page ladder and the LLM stacks (#3311).
pub mod retry_after;
pub mod scraper;
// Markdown chunker — the production `TextChunker` adapter used by the
// vault-search path (paragraph-aware, character-budgeted).
pub mod text_chunker;
// Semantic cleaner over the erased `EmbeddingPort` — replaces the ONNX-tied
// implementation that lived in `webfang_ai`.
pub mod semantic_cleaner;
// Pure SSRF IP validation + redirect policy guard (#703). Shared by the MCP
// entry-point validator and the `wreq` redirect callbacks.
pub mod ssrf;
pub mod user_agent;
// Wizard de setup inicial de providers (ai-providers §8) — setup interactivo,
// NO runtime resolver.
pub mod wizard;

// Elastic ingestion (Issue #51) — hardware autotuning + SQLite persistence.
pub mod autotuning;
// AXTree snapshot engine over raw CDP (#788) — chromium-gated command + compact serializer.
pub mod axtree;
pub mod bridge;
pub mod content_processing;
pub mod cpu_pool;
// Dependency-free JSONL vector sink (headless RAG export). Always compiled — no
// heavy deps — so `--output-vectors` works in the lightweight core binary.
pub mod stream;
// SQLite persistence layer — gated behind `persistence` so the lightweight core
// binary ships without any bundled-libsqlite3 dependency (spec R2 / S2.1).
#[cfg(feature = "persistence")]
pub mod persistence;
