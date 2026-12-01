//! `Container` accessors — the read-only surface over the wired services,
//! moved out of `container.rs` verbatim (file-size ratchet). A child module
//! can read the container's private fields, so nothing changed but the file.

use super::*;

impl Container {
    // ========================================================================
    // Accessor methods
    // ========================================================================

    /// Get the scraper configuration.
    #[must_use]
    pub fn config(&self) -> &ScraperConfig {
        &self.scraper_config
    }

    /// Get the HTTP client port — application code uses the trait, not wreq.
    ///
    /// Returns the shared `Arc` (cheap). [`Container::bind_session_cookies`] is how
    /// a caller binds a request to its own cookie scope.
    #[must_use]
    pub fn http_client(&self) -> Arc<dyn HttpClientPort> {
        self.http_client.clone()
    }

    /// Get the rate limiter, if successfully initialized.
    #[must_use]
    pub fn rate_limiter(&self) -> Option<&Arc<SharedRateLimiter>> {
        self.rate_limiter.as_ref()
    }

    /// Get the URL deduplicator.
    #[must_use]
    pub fn deduplicator(&self) -> &Arc<UrlDeduplicator> {
        &self.deduplicator
    }

    /// The run's ONE dedup identity query policy (#3185, S2).
    #[must_use]
    pub fn dedup_query_policy(&self) -> DedupQueryPolicy {
        self.dedup_query_policy
    }

    /// Get the credential store.
    #[must_use]
    pub fn credential_store(&self) -> &Arc<CredentialStore> {
        &self.credential_store
    }

    /// Get a repository for crawl results (backed by append-only log).
    pub fn crawl_result_repository(&self) -> Option<Arc<dyn CrawlResultRepository>> {
        self.crawl_result_repo.clone()
    }

    /// Get the semantic cleaner port, if one was injected.
    ///
    /// Clones the `Arc` (cheap) so callers can hold the cleaner across an
    /// `.await` without borrowing the container (`async-clone-before-await`).
    pub fn cleaner(&self) -> Option<Arc<dyn SemanticCleaner>> {
        self.cleaner.get().cloned()
    }

    /// Get the embedding port, if one was injected (#386).
    ///
    /// Clones the `Arc` (cheap) so callers can hold the port across an
    /// `.await` without borrowing the container.
    pub fn embedding_port(&self) -> Option<Arc<dyn EmbeddingPort>> {
        self.embedding_port.get().cloned()
    }

    /// Get the note repository, if one was injected (#386).
    pub fn note_repository(&self) -> Option<Arc<dyn NoteRepository>> {
        self.note_repository.get().cloned()
    }

    /// Get the vault note reader port, if one was injected (#1071).
    ///
    /// Clones the `Arc` (cheap) so callers can hold the port across an
    /// `.await` without borrowing the container (`async-clone-before-await`).
    pub fn vault_note_reader(&self) -> Option<Arc<dyn VaultNoteReader>> {
        self.vault_note_reader.get().cloned()
    }

    /// Get the text chunker, if one was injected (#386).
    pub fn text_chunker(&self) -> Option<Arc<dyn TextChunker>> {
        self.text_chunker.get().cloned()
    }

    /// Get the LLM completion port, if one was injected (#789).
    ///
    /// Clones the `Arc` (cheap) so callers can hold the port across an
    /// `.await` without borrowing the container (`async-clone-before-await`).
    pub fn llm_port(&self) -> Option<Arc<dyn LlmPort>> {
        self.llm_port.get().cloned()
    }

    /// Access the elastic ingestion pipeline, if activated.
    #[must_use]
    pub fn elastic_ingestion(&self) -> Option<&ElasticIngestion<DynVectorRepository>> {
        self.elastic_ingestion.as_deref()
    }
}
