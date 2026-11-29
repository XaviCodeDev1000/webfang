//! Results Channel — mpsc-based results collector for URLs
//!
//! Replaces `Arc<Mutex<Vec<T>>>` with tokio mpsc channel for lock-free,
//! backpressure-protected URL collection in high-concurrency crawlers.
//!
//! # Arquitectura
//!
//! ```text
//! Worker Task 1 ──► channel(256) ──┐
//! Worker Task 2 ──►             ├──► Receiver Worker (tokio::spawn)
//! Worker N ──►                  │         │ owns Vec<DiscoveredUrl>
//!                                     │         ▼
//!                                     │    returns Vec on drop(tx)
//!                                     └────────────────────────────
//! ```
//!
//! # Beneficios
//!
//! - **Zero Lock Contention**: No Mutex in hot path
//! - **Backpressure Natural**: bounded channel + await on send()
//! - **Shutdown Determinista**: El canal se cierra cuando todos los tx mueren

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tracing::{debug, error, info, Instrument};

use crate::domain::{CrawlError, DiscoveredUrl};

/// Mensajes para el canal de resultados (URLs descubiertas)
///
/// Usamos DiscoveredUrl porque eso es lo que el crawler colecta.
#[derive(Debug, Clone)]
pub(crate) enum CrawlMessage {
    /// URL scrapeada exitosamente
    Success(DiscoveredUrl),
}

impl CrawlMessage {
    /// Crear mensaje de éxito
    pub fn success(url: DiscoveredUrl) -> Self {
        Self::Success(url)
    }
}

/// Results Collector con canal mpsc para DiscoveredUrl
///
/// Esta estructura es DELGADA: solo provee el transmitter y acceso atómico.
/// El worker (tokio::spawn) es el único dueño del Vec de resultados.
///
/// # Uso
///
/// ```compile_fail
/// let collector = ResultsCollector::new(512, Some(1000));
///
/// // En cada worker:
/// collector.send(CrawlMessage::success(url)).await;
///
/// // Al finalizar:
/// let results = collector.collect().await.expect("collector must drain");
/// ```
pub struct ResultsCollector {
    /// Sender para producir mensajes (clonado para cada worker)
    tx: mpsc::Sender<CrawlMessage>,
    /// Contador atómico para verificar max_pages sin lock
    counter: Arc<AtomicUsize>,
    /// Handle del worker para esperar terminación
    handle: Option<JoinHandle<Vec<DiscoveredUrl>>>,
}

impl Clone for ResultsCollector {
    fn clone(&self) -> Self {
        Self {
            tx: self.tx.clone(),
            counter: Arc::clone(&self.counter),
            handle: None, // Only original puede collect
        }
    }
}

impl ResultsCollector {
    /// Crear nuevo collector con capacidad especificada
    ///
    /// # Arguments
    ///
    /// * `capacity` - Tamaño del buffer del canal (backpressure).
    /// * `max_capacity` - Pre-allocación para el Vec interno
    pub fn new(capacity: usize, max_capacity: Option<usize>) -> Self {
        // tokio mpsc panics on a zero buffer (#780); the CLI parser rejects
        // --max-pages 0, but programmatic / config-file paths still need a
        // backstop. Clamp to 1: identical semantics for the crawl (backpressure
        // channel of 1 slot, no silent loss).
        let capacity = capacity.max(1);
        let (tx, mut rx) = mpsc::channel(capacity);
        let counter = Arc::new(AtomicUsize::new(0));
        let vec_capacity = max_capacity.unwrap_or(capacity);

        // Worker dedicado que posee el receiver y el Vec final
        let _counter_clone = Arc::clone(&counter);
        // Supervised: the JoinHandle is stored in `ResultsCollector.handle`
        // and joined in `collect()`, which returns the collected results.
        #[allow(clippy::disallowed_methods)]
        let handle = tokio::spawn(
            async move {
                let mut results = Vec::with_capacity(vec_capacity);

                // El bucle termina cuando rx se cierra (todos los tx muertos)
                while let Some(CrawlMessage::Success(url)) = rx.recv().await {
                    debug!("Collected: {}", url.url);
                    results.push(url);
                    // Counter already updated in send()
                }

                info!("Collector finished: {} URLs", results.len());
                results
            }
            .in_current_span(),
        );

        Self {
            tx,
            counter,
            handle: Some(handle),
        }
    }

    /// Versión simple con capacidad por defecto
    pub fn with_capacity(capacity: usize) -> Self {
        Self::new(capacity, None)
    }

    /// Verificar si alcanzamos max_pages (sin lock)
    ///
    /// Usa AtomicUsize para chequeo O(1) sin bloqueo.
    #[inline]
    pub fn is_full(&self, max_pages: usize) -> bool {
        self.counter.load(Ordering::Relaxed) >= max_pages
    }

    /// Obtener cantidad actual de resultados
    #[inline]
    pub fn len(&self) -> usize {
        self.counter.load(Ordering::Relaxed)
    }

    /// Verificar si el collector está vacío
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Enviar resultado (con backpressure implícito)
    ///
    /// Si el canal está lleno, esta llamada awaitará.
    pub(crate) async fn send(
        &self,
        msg: CrawlMessage,
    ) -> Result<(), Box<mpsc::error::SendError<CrawlMessage>>> {
        // Every message on this channel is a success URL; update the counter
        // synchronously for is_full() checks.
        self.counter.fetch_add(1, Ordering::Relaxed);
        self.tx.send(msg).await.map_err(Box::new)
    }

    /// Test-only seam: a collector whose worker panics (#3163).
    ///
    /// No crawl input can make the real worker panic, which is why the loss
    /// path stayed unreachable AND silent: such a panic takes every
    /// already-collected page down with the worker. This seam makes that state
    /// reachable from a test instead: `after_pages` messages are collected,
    /// then the worker panics while still holding them.
    #[cfg(test)]
    pub(crate) fn with_panicking_worker(capacity: usize, after_pages: usize) -> Self {
        let (tx, mut rx) = mpsc::channel(capacity.max(1));
        let counter = Arc::new(AtomicUsize::new(0));
        // Supervised by the collector itself: `collect()` awaits this handle.
        #[allow(clippy::disallowed_methods)]
        let handle = tokio::spawn(async move {
            let mut results = Vec::new();
            while results.len() < after_pages {
                match rx.recv().await {
                    Some(CrawlMessage::Success(url)) => results.push(url),
                    None => break,
                }
            }
            panic!("injected collector worker panic (#3163)");
        });
        Self {
            tx,
            counter,
            handle: Some(handle),
        }
    }

    /// Drain the collector and return every page it collected.
    ///
    /// IMPORANTE: Debe llamarse UNA SOLA VEZ al finalizar el crawl.
    ///
    /// # Errors
    ///
    /// Returns [`CrawlError::Internal`] when the worker task panicked. The
    /// worker is the sole owner of the collected pages, so its panic destroys
    /// them: answering `Vec::new()` here reported a clean crawl that collected
    /// nothing while `error_count` stayed at zero — the pages were lost, not
    /// absent (#3163). The count of URLs handed to the collector travels with
    /// the error so the loss is quantified instead of merely admitted.
    pub async fn collect(mut self) -> Result<Vec<DiscoveredUrl>, CrawlError> {
        // Cerrar el canal - el worker recibirá None y terminará
        drop(self.tx);

        // A clone carries no handle: nothing was ever collected through it.
        let Some(handle) = self.handle.take() else {
            return Ok(Vec::new());
        };
        match handle.await {
            Ok(results) => Ok(results),
            Err(e) => {
                let handed = self.counter.load(Ordering::Relaxed);
                error!(error = %e, handed, "results collector worker panicked");
                // `handed` counts every URL this collector accepted onto the
                // channel, not only the ones the worker had already drained.
                // On a panic the channel dies with the worker, so every
                // accepted URL is lost and the count is exact rather than an
                // estimate — the wording says "handed" for that reason.
                Err(CrawlError::Internal(format!(
                    "results collector worker panicked: {e} — all {handed} URL(s) handed to the collector were lost with it"
                )))
            },
        }
    }
}

impl Default for ResultsCollector {
    fn default() -> Self {
        Self::new(256, None)
    }
}

/// Adapter para compatibilidad con código existente
///
/// Wrapper más simple si solo necesitas enviar URLs.
pub struct ResultsAdapter {
    collector: ResultsCollector,
}

impl ResultsAdapter {
    /// Verificar límite
    pub fn is_full(&self, max_pages: usize) -> bool {
        self.collector.is_full(max_pages)
    }

    /// Obtener count
    pub fn len(&self) -> usize {
        self.collector.len()
    }

    /// Verificar si está vacío
    pub fn is_empty(&self) -> bool {
        self.collector.len() == 0
    }
}

#[cfg(test)]
mod tests {
    // Test-only module: every `.unwrap()`/`.expect()` below operates on
    use super::*;
    use url::Url;

    fn make_url(url: &str) -> DiscoveredUrl {
        let u = Url::parse(url).unwrap();
        let parent = Url::parse("https://example.com/").unwrap();
        DiscoveredUrl::html(u, 0, parent)
    }

    // =========================================================================
    // Basic functionality
    // =========================================================================

    #[tokio::test]
    async fn test_collector_basic() {
        let collector = ResultsCollector::new(100, Some(200));

        collector
            .send(CrawlMessage::success(make_url("https://a.com")))
            .await
            .unwrap();
        collector
            .send(CrawlMessage::success(make_url("https://b.com")))
            .await
            .unwrap();

        assert_eq!(collector.len(), 2);

        let results = collector.collect().await.expect("collector must drain");
        assert_eq!(results.len(), 2);
    }

    #[tokio::test]
    async fn test_collector_is_full() {
        let collector = ResultsCollector::new(100, None);

        for i in 0..5 {
            collector
                .send(CrawlMessage::success(make_url(&format!("https://{i}.com"))))
                .await
                .unwrap();
        }

        assert!(collector.is_full(3));
        assert!(!collector.is_full(10));
    }

    #[tokio::test]
    async fn test_collector_concurrent() {
        use tokio::task::JoinSet;

        let collector = ResultsCollector::new(100, None);
        let mut set = JoinSet::new();

        for i in 0..10 {
            let collector = collector.clone();
            set.spawn(async move {
                for j in 0..5 {
                    let url = make_url(&format!("https://worker{i}-{j}.com"));
                    collector.send(CrawlMessage::success(url)).await.ok();
                }
            });
        }

        while set.join_next().await.is_some() {}

        assert_eq!(collector.len(), 50);

        let results = collector.collect().await.expect("collector must drain");
        assert_eq!(results.len(), 50);
    }

    // =========================================================================
    // Delivery and lifecycle tests
    // =========================================================================

    #[tokio::test]
    async fn test_send_before_collect_delivers_message() {
        // Create collector, send a message, then collect (which drops tx).
        // After collect, the internal worker finishes. We verify the worker
        // received the message by checking the collected results.
        let collector = ResultsCollector::new(100, None);

        collector
            .send(CrawlMessage::success(make_url(
                "https://before-collect.com",
            )))
            .await
            .unwrap();

        let results = collector.collect().await.expect("collector must drain");
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].url.as_str(), "https://before-collect.com/");
    }

    #[tokio::test]
    async fn test_collector_empty_by_default() {
        let collector = ResultsCollector::new(100, None);
        assert!(collector.is_empty());
        assert_eq!(collector.len(), 0);
        assert!(!collector.is_full(1));
    }

    #[tokio::test]
    async fn test_collector_clone_does_not_share_handle() {
        let collector = ResultsCollector::new(100, None);
        let clone = collector.clone();

        // Both can send
        clone
            .send(CrawlMessage::success(make_url("https://clone.com")))
            .await
            .unwrap();
        drop(clone); // Drop clone's tx so channel can close

        // Original can collect
        let results = collector.collect().await.expect("collector must drain");
        assert_eq!(results.len(), 1);
    }

    // =========================================================================
    // Loss quantification (#3163)
    // =========================================================================

    /// The failure must say HOW MUCH died with the worker.
    ///
    /// The worker owns the pages, so its panic destroys them; an error that only
    /// admitted "the worker panicked" left the operator unable to tell an empty
    /// crawl from a crawl that lost everything it had already collected — the
    /// number of pages handed over is the only evidence of the size of the loss
    /// (#3163). Two pages reach the collector BEFORE the worker dies, so the
    /// count is real and not zero.
    #[tokio::test]
    async fn issue_3163_panicking_collector_quantifies_the_urls_it_lost() {
        let collector = ResultsCollector::with_panicking_worker(8, 2);
        let first = make_url("https://lost-a.com");
        let second = make_url("https://lost-b.com");
        collector.send(CrawlMessage::success(first)).await.unwrap();
        collector.send(CrawlMessage::success(second)).await.unwrap();

        let error = collector
            .collect()
            .await
            .expect_err("a panicked worker must not report an empty success");
        assert!(
            error.to_string().contains("2 URL(s)"),
            "the failure must quantify the loss it caused, got: {error}"
        );
    }
}
