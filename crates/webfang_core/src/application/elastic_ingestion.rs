//! Elastic ingestion orchestrator — wires the full 7-layer pipeline (Issue #51, PR5).
//!
//! Glues together the PR1–PR4 building blocks into a single fail-fast pipeline
//! per frozen design Decision 2:
//!
//! ```text
//! URL → SHA-256 Check → Semaphore Acquire → HTTP Stream (25MB) →
//!   CPU executor (Rayon: lol_html + ONNX) → SQLite Persist → Release Permits
//! ```
//!
//! # Architecture (frozen Decision 1: monomorphization)
//!
//! `ElasticIngestion<R: VectorRepository>` is generic over the repository
//! trait and monomorphized at compile time — no `Box<dyn Future>`, no heap
//! allocation for dispatch. This resolves the `async fn`-in-trait non-`Send` /
//! non-`dyn` problem left open by PR4: the repo's native `async fn` methods
//! are awaited on the orchestrator's own task, so no cross-thread `Send` future
//! is ever constructed.
//!
//! # Fail-fast (frozen Decision 3: no internal retries)
//!
//! - CPU panic  → `tracing::error!`, `PermitGuard` drops (RAII), propagate
//!   `ScraperError::Ingestion`. No sleep/backoff.
//! - Network err → `tracing::warn!`, `PermitGuard` drops (RAII), propagate.
//!   Retries are delegated to the top-level URL queue (future work).
//!
//! # Batch processing (Issue #124)
//!
//! [`ingest_batch`](ElasticIngestion::ingest_batch) processes multiple URLs
//! concurrently via `buffer_unordered`, which polls futures on the current
//! task (cooperative concurrency) — no `Arc` or task spawning needed.

use std::fmt;

use sha2::{Digest, Sha256};
use tracing::{error, info, warn};

use crate::domain::cpu_executor::{CpuExecutorPort, ProcessedChunk};
use crate::domain::crawler_port::ResourceDownloadPort;
use crate::domain::repository::VectorRepository;
use crate::domain::url_validation::{normalize_url, NormalizeConfig, RemoveQueryParameters};
use crate::domain::Sha256Hex;
use crate::error::ScraperError;

/// Elastic ingestion pipeline orchestrator (frozen Decision 1).
///
/// Generic over the [`VectorRepository`] trait and monomorphized at compile
/// time, so the repo's native `async fn` methods are awaited inline without
/// `Box<dyn Future>` or `dyn` dispatch.
///
/// Construct with [`ElasticIngestion::new`]; optionally inject a
/// [`SemanticCleaner`] via [`ElasticIngestion::with_cleaner`]
/// (frozen Decision 5).
///
/// [`SemanticCleaner`]: crate::domain::semantic_cleaner::SemanticCleaner
pub struct ElasticIngestion<R: VectorRepository + Send + Sync> {
    downloader: std::sync::Arc<dyn ResourceDownloadPort>,
    bridge: std::sync::Arc<dyn CpuExecutorPort>,
    repository: R,
    config: crate::domain::config::AutotuningConfig,
    /// Optional semantic cleaner (frozen Decision 5). When `Some`, the
    /// orchestrator runs the cleaner's async `clean()` (HTML chunking +
    /// embeddings) instead of the bridge's sync lol_html text extraction.
    /// `None` → `embedding = None`.
    ///
    /// Deviation from Decision 1's exact 4-field struct: this 5th field is
    /// unavoidable — `SemanticCleaner::clean()` is async, so
    /// embeddings cannot run in the sync Rayon bridge closure and must live in
    /// the orchestrator's async context. See PR5 apply-progress for the full
    /// rationale.
    cleaner: Option<std::sync::Arc<dyn crate::domain::semantic_cleaner::SemanticCleaner>>,
}

impl<R: VectorRepository + Send + Sync> ElasticIngestion<R> {
    /// Wire the four pipeline components (frozen Decision 1: monomorphization).
    ///
    /// The repository is generic and monomorphized at compile time. Since
    /// [`ingest_batch`](Self::ingest_batch) uses `buffer_unordered`
    /// (cooperative concurrency on the current task), the repository is
    /// borrowed by `&self` across all futures — no `Arc` sharing is needed.
    #[must_use]
    pub fn new(
        downloader: std::sync::Arc<dyn ResourceDownloadPort>,
        bridge: std::sync::Arc<dyn CpuExecutorPort>,
        repository: R,
        config: crate::domain::config::AutotuningConfig,
    ) -> Self {
        Self {
            downloader,
            bridge,
            repository,
            config,
            cleaner: None,
        }
    }

    /// Inject an ONNX [`SemanticCleaner`] for embedding generation (Decision 5).
    ///
    /// When set, [`run`](Self::run) routes HTML through the cleaner's async
    /// `clean()` (HTML chunking + 384-dim embeddings) instead of the bridge's
    /// sync `lol_html` text extraction. `SemanticCleaner::clean()` is async, so
    /// it cannot run in the sync Rayon bridge closure and must live here.
    ///
    /// [`SemanticCleaner`]: crate::domain::semantic_cleaner::SemanticCleaner
    #[must_use]
    pub fn with_cleaner(
        mut self,
        cleaner: std::sync::Arc<dyn crate::domain::semantic_cleaner::SemanticCleaner>,
    ) -> Self {
        self.cleaner = Some(cleaner);
        self
    }

    /// Run the full 7-layer pipeline for a single URL (frozen Decision 2).
    ///
    /// Fail-fast (Decision 3): no internal retries/sleep. Network and CPU
    /// errors propagate immediately after logging; `PermitGuard` RAII (inside
    /// the downloader) releases byte-weighted permits on every path.
    ///
    /// # Errors
    ///
    /// Returns [`ScraperError`] on network failure, CPU panic, or persistence
    /// failure.
    pub async fn run(&self, url: &str) -> Result<(), ScraperError> {
        info!(
            cpu_cores = self.config.cpu_cores,
            ram_budget_bytes = self.config.ram_budget_bytes,
            %url,
            "iniciando ingestión elástica"
        );

        // Layer 1+3: HTTP download (PR2 byte-weighted semaphore + PermitGuard RAII).
        // Fail-fast: network error → warn + propagate (no retry).
        let bytes = self.download_bytes(url).await?;
        let size = bytes.len() as u64;

        // Layer 2: SHA-256 content hash.
        let hash = sha256_hex(&bytes);

        // Layer: dedup short-circuit (Decision 3) — skip CPU + persist if known.
        if self.is_duplicate(url, hash.as_str()).await? {
            return Ok(());
        }

        // Layer 4: CPU-bound cleaning (Rayon: lol_html via CpuBridge) — OR, under
        // `ai` with a cleaner set, the ONNX semantic pipeline (async embeddings).
        // Fail-fast: CPU panic → error + propagate (no retry).
        let chunks = self.clean_chunks(url, bytes, size).await?;

        // Layer 5: SQLite persist (resource + each chunk).
        let title = extract_title(&chunks);
        self.persist_chunks(url, &title, hash.as_str(), size, chunks)
            .await?;

        info!(%url, %hash, "ingestion completed");
        Ok(())
    }

    /// Dedup short-circuit: when the content hash is already persisted for the
    /// SAME URL, log and return `true` so the caller skips CPU cleaning and
    /// persistence.
    ///
    /// Uses a composite key `(normalized_url, content_hash)`: a hash match alone
    /// is insufficient — two different URLs with identical content (mirrored
    /// pages, default server pages) must NOT deduplicate each other. When the
    /// hash matches but the normalized URL differs, ingestion continues.
    async fn is_duplicate(&self, url: &str, hash: &str) -> Result<bool, ScraperError> {
        if let Some(existing_url) = self.repository.resource_exists_by_hash(hash).await? {
            let canonical_existing = normalize_url(
                &existing_url,
                &NormalizeConfig {
                    strip_www: true,
                    query_policy: RemoveQueryParameters::All,
                },
            );
            let canonical_current = normalize_url(
                url,
                &NormalizeConfig {
                    strip_www: true,
                    query_policy: RemoveQueryParameters::All,
                },
            );
            if canonical_existing == canonical_current {
                warn!(
                    url = %url,
                    existing_url = %existing_url,
                    "resource already persisted; skipping pipeline (dedup)"
                );
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Layer 1+3: download the URL, mapping a network failure to a warn +
    /// propagate (fail-fast, no retry).
    async fn download_bytes(&self, url: &str) -> Result<Vec<u8>, ScraperError> {
        match self.downloader.download(url).await {
            Ok(b) => Ok(b),
            Err(e) => {
                warn!(%url, error = %e, "download failed: aborting pipeline");
                Err(e)
            },
        }
    }

    /// Layer 4: dispatch the downloaded bytes through the CPU cleaning pipeline.
    /// With a cleaner set, routes through the semantic cleaner; otherwise
    /// through the CpuBridge.
    async fn clean_chunks(
        &self,
        url: &str,
        bytes: Vec<u8>,
        size: u64,
    ) -> Result<Vec<ProcessedChunk>, ScraperError> {
        if let Some(cleaner) = &self.cleaner {
            self.cleaner_chunks(cleaner, url, &bytes).await
        } else {
            self.bridge_chunks(url, bytes, size).await
        }
    }

    /// Layer 5: persist the resource row and each chunk row to the repository.
    async fn persist_chunks(
        &self,
        url: &str,
        title: &str,
        hash: &str,
        size: u64,
        chunks: Vec<ProcessedChunk>,
    ) -> Result<(), ScraperError> {
        self.repository
            .save_resource(url, title, hash, size)
            .await?;
        for (idx, chunk) in chunks.into_iter().enumerate() {
            let chunk_id = format!("{hash}-{idx}");
            self.repository
                .save_chunk(
                    &chunk_id,
                    url,
                    idx as i64,
                    &chunk.content,
                    chunk.embedding.as_deref(),
                    chunk.spans.as_deref(),
                )
                .await?;
        }
        Ok(())
    }

    /// Process multiple URLs concurrently using `buffer_unordered` (Issue #124).
    ///
    /// Concurrency is bounded by `self.config.cpu_cores` — at most that many
    /// futures are polled simultaneously, which IS the backpressure mechanism
    /// (no unbounded queue growth). Uses a collect-all error strategy: every URL
    /// is attempted regardless of individual failures.
    ///
    /// Panics from individual futures are caught per-future via
    /// `catch_unwind` + `AssertUnwindSafe` and counted separately in
    /// [`BatchResult::panics`].
    ///
    /// # Results
    ///
    /// Returns `Ok(BatchResult)` aggregating successes, errors, and panics.
    /// Individual URL failures are captured in [`BatchResult::errors`];
    /// systemic failures (e.g. infrastructure collapse) return
    /// `Err(ScraperError)`. Inspect the fields to decide whether the batch
    /// met your quality bar.
    pub async fn ingest_batch(&self, urls: &[String]) -> Result<BatchResult, ScraperError> {
        use futures::stream::{self, StreamExt};
        use futures::FutureExt;
        use std::panic::AssertUnwindSafe;

        if urls.is_empty() {
            return Ok(BatchResult::default());
        }

        info!(
            count = urls.len(),
            concurrency = self.config.cpu_cores,
            "starting batch ingestion"
        );

        let results = stream::iter(urls.iter().cloned())
            // Panic contract (#1219): panics are caught, process survives (requires unwind, never panic = "abort").
            .map(|url| AssertUnwindSafe(async move { self.run(&url).await }).catch_unwind())
            .buffer_unordered(self.config.cpu_cores)
            .collect::<Vec<_>>()
            .await;

        let batch = Self::aggregate_results(results);

        info!(
            success = batch.success,
            errors = batch.errors.len(),
            panics = batch.panics,
            "lote completado"
        );

        Ok(batch)
    }

    /// Fold the per-URL outcomes into a [`BatchResult`], counting successes,
    /// collecting errors, and counting panics separately.
    fn aggregate_results(
        results: Vec<Result<Result<(), ScraperError>, Box<dyn std::any::Any + Send>>>,
    ) -> BatchResult {
        let mut batch = BatchResult::default();
        for result in results {
            match result {
                Ok(Ok(())) => batch.success += 1,
                Ok(Err(e)) => {
                    warn!(error = %e, "individual ingestion failed in batch");
                    batch.errors.push(e);
                },
                Err(_) => {
                    error!("panic during individual ingestion in batch");
                    batch.panics += 1;
                },
            }
        }
        batch
    }

    /// Dispatch the downloaded bytes through the [`CpuExecutorPort`] (sync
    /// lol_html text extraction, `embedding = None`). Shared by both the
    /// `ai`-without-cleaner path and the no-`ai` build.
    async fn bridge_chunks(
        &self,
        url: &str,
        bytes: Vec<u8>,
        size: u64,
    ) -> Result<Vec<ProcessedChunk>, ScraperError> {
        // Port contract: the caller hands over already-decoded text — the
        // port doc keeps `from_utf8_lossy` as a boundary concern, applied
        // before dispatch. The CPU-side shim re-decodes idempotently, so
        // the processed output is byte-identical to the pre-port pipeline.
        let content = String::from_utf8_lossy(&bytes).into_owned();
        match self
            .bridge
            .dispatch_resource(url.to_string(), content, size)
            .await
        {
            Ok(Ok(chunks)) => Ok(chunks),
            Ok(Err(e)) => {
                error!(%url, error = %e, "CPU processing failed: aborting pipeline");
                Err(e)
            },
            Err(_) => Err(ScraperError::ingestion(
                "canal CPU bridge cerrado prematuramente",
            )),
        }
    }

    /// Route HTML through the semantic cleaner (async: chunking + embeddings)
    /// when a cleaner is wired via [`with_cleaner`](Self::with_cleaner).
    async fn cleaner_chunks(
        &self,
        cleaner: &std::sync::Arc<dyn crate::domain::semantic_cleaner::SemanticCleaner>,
        url: &str,
        bytes: &[u8],
    ) -> Result<Vec<ProcessedChunk>, ScraperError> {
        let html = String::from_utf8_lossy(bytes);
        let doc_chunks = cleaner
            .clean(url, &html)
            .await
            .map_err(|e| ScraperError::ingestion(format!("limpieza semántica falló: {e}")))?;
        Ok(doc_chunks
            .into_iter()
            .map(|dc| ProcessedChunk {
                content: dc.content,
                embedding: dc.embeddings,
                spans: dc.chunk_spans,
            })
            .collect())
    }
}

/// Aggregate result of a batch ingestion run via
/// [`ElasticIngestion::ingest_batch`].
///
/// Collects successes, errors, and panics from concurrent URL processing.
/// Uses a collect-all strategy (not fail-fast): every URL is attempted
/// regardless of individual failures.
#[derive(Debug, Default)]
pub struct BatchResult {
    /// Number of URLs successfully ingested (including dedup short-circuits).
    pub success: usize,
    /// Errors encountered during ingestion (network, CPU, persistence).
    pub errors: Vec<ScraperError>,
    /// Number of futures that panicked during processing.
    pub panics: usize,
}

impl fmt::Display for BatchResult {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "lote completado: {} éxitos, {} errores, {} pánicos",
            self.success,
            self.errors.len(),
            self.panics
        )
    }
}

/// SHA-256 digest of the bytes as the validated [`Sha256Hex`] newtype
/// (#1118). The hand-rolled hex loop this replaced is now owned by the
/// domain value object — the `{hash}-{index}` chunk id the sink parses
/// back out is non-empty lowercase 64-hex by construction.
fn sha256_hex(bytes: &[u8]) -> Sha256Hex {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    Sha256Hex::from_digest(hasher.finalize().into())
}

/// Derive a best-effort title from the first chunk's first line (≤200 chars).
/// Empty when no chunks or an empty first line — the schema allows NULL titles.
fn extract_title(chunks: &[ProcessedChunk]) -> String {
    chunks
        .first()
        .and_then(|c| c.content.lines().next())
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|t| t.chars().take(200).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    /// #1615 (F11 / G-3 / G-4 / G-5): these tests drive real fetches against
    /// wiremock's 127.0.0.1, which the literal-IP entry guard now refuses.
    /// `EnvGuard::entry_guard_off()` disarms the guard for its lifetime — the
    /// named constructor is the repo's rule, so each call site stays one line.
    fn entry_off() -> webfang_test_utils::EnvGuard {
        webfang_test_utils::EnvGuard::entry_guard_off()
    }
    use super::*;
    #[cfg(not(miri))]
    use crate::infrastructure::cpu_pool::RayonCpuPool;
    #[cfg(not(miri))]
    use crate::infrastructure::crawler::resource_downloader::ResourceDownloadConfig;
    use std::collections::HashMap;
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::{Arc, Mutex};
    #[cfg(not(miri))]
    use wiremock::matchers::{method, path};
    #[cfg(not(miri))]
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use crate::domain::text_chunker::ByteSpan;

    /// Shared in-memory state for the mock repo (Arc so the test keeps a handle
    /// after handing a clone to the orchestrator).
    #[derive(Default)]
    struct RepoState {
        resources: HashMap<String, (String, String, u64)>,
        chunks: Vec<ChunkRecord>,
    }

    /// In-memory chunk record: (id, resource_url, index, content, embedding,
    /// spans). The spans field is what #2429 AC2 plumbs to the sink; the
    /// mock records it so assertions can pin the transport.
    type ChunkRecord = (
        String,
        String,
        i64,
        String,
        Option<Vec<f32>>,
        Option<Vec<ByteSpan>>,
    );

    /// In-memory `VectorRepository` (the trait is NOT sealed, so the crate's
    /// test module can implement it — no SQLite needed for orchestrator unit tests).
    #[derive(Clone, Default)]
    struct InMemoryRepo {
        state: Arc<Mutex<RepoState>>,
    }

    impl VectorRepository for InMemoryRepo {
        fn save_resource<'a>(
            &'a self,
            url: &'a str,
            title: &'a str,
            content_hash: &'a str,
            size_bytes: u64,
        ) -> Pin<Box<dyn Future<Output = Result<String, ScraperError>> + Send + 'a>> {
            Box::pin(async move {
                let mut res = self.state.lock().expect("repo mutex poisoned");
                if let Some((existing_url, _, _)) = res.resources.get(content_hash) {
                    return Ok(existing_url.clone());
                }
                res.resources.insert(
                    content_hash.to_string(),
                    (url.to_string(), title.to_string(), size_bytes),
                );
                Ok(url.to_string())
            })
        }

        fn save_chunk<'a>(
            &'a self,
            id: &'a str,
            resource_url: &'a str,
            chunk_index: i64,
            content: &'a str,
            embedding: Option<&'a [f32]>,
            spans: Option<&'a [ByteSpan]>,
        ) -> Pin<Box<dyn Future<Output = Result<(), ScraperError>> + Send + 'a>> {
            Box::pin(async move {
                self.state
                    .lock()
                    .expect("repo mutex poisoned")
                    .chunks
                    .push((
                        id.to_string(),
                        resource_url.to_string(),
                        chunk_index,
                        content.to_string(),
                        embedding.map(|e| e.to_vec()),
                        spans.map(|s| s.to_vec()),
                    ));
                Ok(())
            })
        }

        fn resource_exists_by_hash<'a>(
            &'a self,
            content_hash: &'a str,
        ) -> Pin<Box<dyn Future<Output = Result<Option<String>, ScraperError>> + Send + 'a>>
        {
            Box::pin(async move {
                Ok(self
                    .state
                    .lock()
                    .expect("repo mutex poisoned")
                    .resources
                    .get(content_hash)
                    .map(|(u, _, _)| u.clone()))
            })
        }

        fn get_vector<'a>(
            &'a self,
            _chunk_id: &'a str,
        ) -> Pin<Box<dyn Future<Output = Result<Option<Vec<f32>>, ScraperError>> + Send + 'a>>
        {
            Box::pin(async move { Ok(None) })
        }
    }

    // ====================================================================
    // wreq/HTTP-dependent orchestrator tests
    //
    // Miri interpreta MIR y no puede ejecutar C FFI. make_orchestrator()
    // construye un wreq::Client que depende de btls-sys (BoringSSL →
    // TLS_method FFI). Aislar estos tests en un solo bloque #[cfg(not(miri))]
    // evita parchear test por test y mantiene Miri enfocado en detectar UB
    // en la lógica Rust pura.
    // ====================================================================

    #[cfg(not(miri))]
    mod wreq {
        use super::*;
        use crate::infrastructure::crawler::resource_downloader::ResourceDownloader;

        fn make_orchestrator(repo: InMemoryRepo) -> ElasticIngestion<InMemoryRepo> {
            let client = ::wreq::Client::builder()
                .build()
                .expect("fallo construyendo cliente wreq de prueba");
            let semaphore = Arc::new(tokio::sync::Semaphore::new(1 << 20));
            let downloader = Arc::new(ResourceDownloader::with_config(
                semaphore,
                client,
                ResourceDownloadConfig {
                    global_timeout_seconds: 5,
                    chunk_timeout_seconds: 5,
                    max_size_bytes: 1024 * 1024,
                    ..ResourceDownloadConfig::default()
                },
            ));
            let pool = RayonCpuPool::new(2).expect("pool de 2 hilos");
            let bridge = Arc::new(crate::infrastructure::bridge::CpuBridge::new(
                pool,
                Arc::new(crate::infrastructure::content_processing::AggressiveProcessor),
            ));
            let config = crate::domain::config::AutotuningConfig {
                cpu_cores: 2,
                ram_budget_bytes: 1 << 20,
            };
            ElasticIngestion::new(downloader, bridge, repo, config)
        }

        async fn serve_html(body: &str) -> (MockServer, String) {
            let server = MockServer::start().await;
            Mock::given(method("GET"))
                .and(path("/"))
                .respond_with(ResponseTemplate::new(200).set_body_bytes(body.as_bytes().to_vec()))
                .mount(&server)
                .await;
            let url = format!("{}/", server.uri());
            (server, url)
        }

        #[tokio::test]
        async fn test_run_persists_resource_and_chunk() {
            let _entry_off = entry_off();
            let repo = InMemoryRepo::default();
            let orc = make_orchestrator(repo.clone());
            let (_server, url) =
                serve_html("<nav>menu</nav><main><p>hello elastic world</p></main>").await;

            orc.run(&url).await.expect("pipeline debe completarse");

            let state = repo.state.lock().expect("repo mutex poisoned");
            assert_eq!(
                state.resources.len(),
                1,
                "exactamente un recurso persistido"
            );
            let (_hash, (saved_url, _title, size)) =
                state.resources.iter().next().expect("un recurso");
            assert_eq!(saved_url, &url);
            assert!(*size > 0, "size_bytes debe ser positivo");
            assert_eq!(state.chunks.len(), 1, "exactamente un chunk persistido");
            let chunk = &state.chunks[0];
            assert_eq!(chunk.1, url, "chunk enlaza al recurso correcto");
            assert_eq!(chunk.2, 0, "primer chunk_index == 0");
            assert!(
                chunk.3.contains("hello elastic world"),
                "contenido limpio persistido: {}",
                chunk.3
            );
            assert!(
                !chunk.3.contains("menu"),
                "el boilerplate (nav) no debe persistir: {}",
                chunk.3
            );
            assert!(
                chunk.4.is_none(),
                "sin limpiador ONNX, embedding debe ser None"
            );
        }

        #[tokio::test]
        async fn test_run_dedup_short_circuits_when_hash_exists() {
            let _entry_off = entry_off();
            let repo = InMemoryRepo::default();
            let orc = make_orchestrator(repo.clone());
            let (_server, url) = serve_html("<main><p>duplicate content</p></main>").await;

            orc.run(&url).await.expect("primera ingestión ok");
            let after_first = {
                let s = repo.state.lock().expect("poisoned");
                (s.resources.len(), s.chunks.len())
            };
            assert_eq!(after_first, (1, 1));

            orc.run(&url).await.expect("segunda ingestión (dedup) ok");
            let after_second = {
                let s = repo.state.lock().expect("poisoned");
                (s.resources.len(), s.chunks.len())
            };
            assert_eq!(
                after_second,
                (1, 1),
                "dedup debe impedir filas duplicadas para el mismo content_hash"
            );
        }

        #[tokio::test]
        async fn test_run_network_error_propagates_without_retry() {
            let repo = InMemoryRepo::default();
            let orc = make_orchestrator(repo.clone());
            let port = {
                let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
                listener.local_addr().expect("addr").port()
            };
            let url = format!("http://127.0.0.1:{port}/");

            let result = orc.run(&url).await;
            assert!(result.is_err(), "error de red debe propagarse (fail-fast)");
            let state = repo.state.lock().expect("repo mutex poisoned");
            assert!(
                state.resources.is_empty() && state.chunks.is_empty(),
                "ningún recurso/chunk debe persistirse tras un fallo de red"
            );
        }

        #[tokio::test]
        async fn test_ingest_batch_all_success() {
            let _entry_off = entry_off();
            let repo = InMemoryRepo::default();
            let orc = make_orchestrator(repo.clone());

            let (_s1, u1) = serve_html("<main><p>content alpha</p></main>").await;
            let (_s2, u2) = serve_html("<main><p>content beta</p></main>").await;
            let (_s3, u3) = serve_html("<main><p>content gamma</p></main>").await;

            let urls = vec![u1, u2, u3];
            let result = orc.ingest_batch(&urls).await.expect("batch should succeed");

            assert_eq!(result.success, 3, "all three URLs should succeed");
            assert!(result.errors.is_empty(), "no errors expected");
            assert_eq!(result.panics, 0, "no panics expected");

            let state = repo.state.lock().expect("repo mutex poisoned");
            assert_eq!(
                state.resources.len(),
                3,
                "three distinct resources persisted"
            );
        }

        #[tokio::test]
        async fn test_ingest_batch_mixed_results() {
            let _entry_off = entry_off();
            let repo = InMemoryRepo::default();
            let orc = make_orchestrator(repo.clone());

            let (_s1, u1) = serve_html("<main><p>good content one</p></main>").await;
            let (_s2, u2) = serve_html("<main><p>good content two</p></main>").await;

            // A URL that will fail with a connection-refused error.
            let bad_port = {
                let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
                listener.local_addr().expect("addr").port()
            };
            let bad_url = format!("http://127.0.0.1:{bad_port}/");

            let urls = vec![u1, bad_url, u2];
            let result = orc.ingest_batch(&urls).await.expect("batch should succeed");

            assert_eq!(result.success, 2, "two URLs should succeed");
            assert_eq!(result.errors.len(), 1, "one URL should error");
            assert_eq!(result.panics, 0, "no panics expected");
        }

        #[tokio::test]
        async fn test_ingest_batch_empty_input() {
            let repo = InMemoryRepo::default();
            let orc = make_orchestrator(repo.clone());

            let urls: Vec<String> = Vec::new();
            let result = orc.ingest_batch(&urls).await.expect("batch should succeed");

            assert_eq!(result.success, 0, "no successes on empty input");
            assert!(result.errors.is_empty(), "no errors on empty input");
            assert_eq!(result.panics, 0, "no panics on empty input");

            let state = repo.state.lock().expect("repo mutex poisoned");
            assert!(
                state.resources.is_empty() && state.chunks.is_empty(),
                "nothing persisted on empty input"
            );
        }

        #[tokio::test]
        async fn test_ingest_batch_dedup() {
            let _entry_off = entry_off();
            let repo = InMemoryRepo::default();
            let orc = make_orchestrator(repo.clone());
            let (_server, url) = serve_html("<main><p>unique batch dedup content</p></main>").await;

            // First batch: persists the resource.
            let urls = vec![url.clone()];
            let first = orc.ingest_batch(&urls).await.expect("batch should succeed");
            assert_eq!(first.success, 1, "first ingestion should succeed");
            assert!(first.errors.is_empty(), "no errors on first run");

            let after_first = {
                let s = repo.state.lock().expect("poisoned");
                (s.resources.len(), s.chunks.len())
            };
            assert_eq!(
                after_first,
                (1, 1),
                "one resource + one chunk after first run"
            );

            // Second batch: same URL — dedup short-circuit returns Ok(()).
            let second = orc.ingest_batch(&urls).await.expect("batch should succeed");
            assert_eq!(second.success, 1, "dedup should still count as success");
            assert!(second.errors.is_empty(), "no errors on dedup run");

            let after_second = {
                let s = repo.state.lock().expect("poisoned");
                (s.resources.len(), s.chunks.len())
            };
            assert_eq!(
                after_second,
                (1, 1),
                "dedup must prevent duplicate resource and chunk rows"
            );
        }

        /// Regression test for #652 Bug 6: two DIFFERENT URLs with identical
        /// content hash must NOT deduplicate each other.
        /// Composite key is (normalized_url, content_hash) — hash collision
        /// alone is insufficient.
        #[tokio::test]
        async fn test_is_duplicate_different_urls_same_hash_not_deduped() {
            let repo = InMemoryRepo::default();
            let hash = "abc123";

            // Pre-populate the repo: hash exists for URL A.
            {
                let mut state = repo.state.lock().expect("repo mutex poisoned");
                state.resources.insert(
                    hash.to_string(),
                    (
                        "http://host:8942/index.html".to_string(),
                        "title".to_string(),
                        100,
                    ),
                );
            }

            let orc = make_orchestrator(repo.clone());

            // Same hash, different URL → NOT a duplicate.
            let result = orc
                .is_duplicate("http://host:8943/index.html", hash)
                .await
                .expect("is_duplicate must not error");
            assert!(!result, "different URL with same hash must NOT dedup");

            // Same hash, same URL → IS a duplicate.
            let result = orc
                .is_duplicate("http://host:8942/index.html", hash)
                .await
                .expect("is_duplicate must not error");
            assert!(result, "same URL with same hash must dedup");

            // Verify the repo state was unchanged (no ingestion happened).
            let state = repo.state.lock().expect("repo mutex poisoned");
            assert_eq!(state.resources.len(), 1, "no new resource inserted");
            assert!(
                state.chunks.is_empty(),
                "no chunks inserted (is_duplicate is a read-only check)"
            );
        }
    }

    // ---- Task 5.1: static Send + Sync (orchestrator is shareable) ----

    #[test]
    fn test_elastic_ingestion_is_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<ElasticIngestion<InMemoryRepo>>();
        // The bridge field must keep its port type (`CpuExecutorPort`):
        // an `Arc<dyn CpuExecutorPort>` — `Send + Sync` via the trait's
        // supertraits — so the orchestrator stays shareable across tasks.
        assert_send_sync::<std::sync::Arc<dyn CpuExecutorPort>>();
    }

    /// Integrity: the content-hash producer emits lowercase hex (no uppercase),
    /// and matches a known SHA-256 vector. This is the value upstream feeds into
    /// `StreamRepository`'s `{hash}-{index}` chunk id, so it must stay lowercase.
    #[test]
    fn contract_sha256_hex_producer_is_lowercase() {
        // SHA-256 of the empty input (well-known vector). The manual
        // "is 64 lowercase hex" assertions this test used to carry are gone:
        // the producer returns `Sha256Hex`, whose only constructors cannot
        // emit another shape (#1118).
        let empty = sha256_hex(&[]);
        assert_eq!(
            empty.as_str(),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            "must match the known empty-input SHA-256 digest"
        );

        // Non-empty input stays a valid digest too.
        let sample = sha256_hex(b"webfang");
        assert_eq!(sample.as_str().len(), Sha256Hex::HEX_LEN);
    }
}
