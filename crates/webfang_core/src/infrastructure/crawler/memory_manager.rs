//! Memory Manager Module
//!
//! Manages memory usage for large sitemap processing through page iterators
//! and disk swapping for extremely large datasets.

use crate::infrastructure::crawler::SitemapUrl;

/// Errors that can occur during memory management
#[derive(Debug, thiserror::Error)]
pub(crate) enum MemoryError {
    #[error("memory limit exceeded: {0} MB")]
    MemoryLimitExceeded(usize),
    #[error("disk swap failed: {0}")]
    DiskSwapFailed(String),
}

/// Result type for memory operations
pub(crate) type Result<T> = std::result::Result<T, MemoryError>;

/// Manages memory usage for large URL collections
pub struct MemoryManager {
    memory_limit_mb: usize,
    enable_disk_swap: bool,
    temp_dir: Option<std::path::PathBuf>,
}

impl MemoryManager {
    /// Create new memory manager with default settings
    pub fn new() -> Self {
        Self {
            memory_limit_mb: 500,
            enable_disk_swap: false,
            temp_dir: None,
        }
    }

    /// Create with custom memory limit
    pub fn with_memory_limit(memory_limit_mb: usize) -> Self {
        Self {
            memory_limit_mb,
            ..Self::new()
        }
    }

    /// Enable disk swapping with temp directory
    pub fn with_disk_swap(temp_dir: std::path::PathBuf) -> Self {
        Self {
            enable_disk_swap: true,
            temp_dir: Some(temp_dir),
            ..Self::new()
        }
    }

    /// The configured memory budget, in MB.
    ///
    /// Exposed so the sitemap-index aggregate path can emit the limit in its
    /// structured observability fields (#1822).
    pub(crate) fn memory_limit_mb(&self) -> usize {
        self.memory_limit_mb
    }

    /// Check that `urls` fits the configured memory budget without disk swap.
    ///
    /// Same estimator as the non-swap branch of [`Self::handle_disk_swapping`]:
    /// each URL is charged roughly 2 KB. The sitemap-index aggregate path
    /// calls this after every successful child so the combined URL set is
    /// bounded even though children are processed incrementally (#1822).
    pub(crate) fn ensure_within_budget(&self, urls: &[SitemapUrl]) -> Result<()> {
        // Each URL takes roughly 2KB when stored in memory
        let estimated_bytes = urls.len() * 2000;
        let estimated_mb = estimated_bytes / (1024 * 1024);
        if estimated_mb >= self.memory_limit_mb {
            return Err(MemoryError::MemoryLimitExceeded(estimated_mb));
        }
        Ok(())
    }

    /// Handle disk swapping for extremely large URL collections
    ///
    /// When the number of URLs exceeds the memory limit, this method
    /// writes URLs to disk in chunks.
    pub(crate) fn handle_disk_swapping(&self, urls: &[SitemapUrl]) -> Result<()> {
        if !self.enable_disk_swap {
            // Disk swapping disabled, check memory limit
            return self.ensure_within_budget(urls);
        }

        // Disk swapping enabled
        let temp_dir = self
            .temp_dir
            .as_ref()
            .ok_or_else(|| MemoryError::DiskSwapFailed("temp directory not set".to_string()))?;

        // Write URLs to disk in chunks
        let chunk_size = 10_000;
        for (chunk_idx, chunk) in urls.chunks(chunk_size).enumerate() {
            let file_path = temp_dir.join(format!("urls_chunk_{chunk_idx}.txt"));
            let mut content = String::new();
            for url in chunk {
                content.push_str(url.url.as_str());
                content.push('\n');
            }

            std::fs::write(&file_path, content).map_err(|e| {
                MemoryError::DiskSwapFailed(format!("failed to write chunk {chunk_idx}: {e}"))
            })?;
        }

        Ok(())
    }
}

impl Default for MemoryManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::crawler::SitemapUrl;
    use std::fs;
    use tempfile::TempDir;
    use url::Url;

    #[test]
    fn test_memory_manager_creation() {
        let manager = MemoryManager::new();
        assert_eq!(manager.memory_limit_mb, 500);
        assert!(!manager.enable_disk_swap);
    }

    #[test]
    fn test_handle_disk_swapping_without_swap() {
        let manager = MemoryManager::new();
        let urls = vec![
            SitemapUrl::new(Url::parse("https://example.com/1").unwrap()),
            SitemapUrl::new(Url::parse("https://example.com/2").unwrap()),
        ];

        // Should succeed without disk swap enabled
        let result = manager.handle_disk_swapping(&urls);
        assert!(result.is_ok());
    }

    #[cfg_attr(miri, ignore)] // 15,000-URL disk write takes ~27m wall under Miri (#751, run 31983525568: 01:07→01:35)
    #[test]
    fn test_handle_disk_swapping_with_swap() {
        let temp_dir = TempDir::new().unwrap();
        let manager = MemoryManager::with_disk_swap(temp_dir.path().to_path_buf());

        let urls: Vec<SitemapUrl> = (0..15_000)
            .map(|i| SitemapUrl::new(Url::parse(&format!("https://example.com/page{i}")).unwrap()))
            .collect();

        // Should write chunks to disk
        let result = manager.handle_disk_swapping(&urls);
        assert!(result.is_ok());

        // Verify chunks were written
        let chunks = fs::read_dir(temp_dir.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().to_string_lossy().contains("urls_chunk_"))
            .count();
        assert!(chunks > 0, "Expected at least one chunk file");
    }

    #[cfg_attr(miri, ignore)] // 525-URL loop hangs under Miri (100x slowdown makes test exceed timeout)
    #[test]
    fn test_handle_disk_swapping_memory_limit_exceeded() {
        let manager = MemoryManager::with_memory_limit(1); // 1MB limit
                                                           // 525 URLs * 2000 bytes = 1,050,000 bytes >= 1,048,576 bytes (1MB)
        let url_count_that_exceeds = 525;
        let urls: Vec<SitemapUrl> = (0..url_count_that_exceeds)
            .map(|i| SitemapUrl::new(Url::parse(&format!("https://example.com/page{i}")).unwrap()))
            .collect();

        // Should fail due to memory limit when disk swap disabled
        let result = manager.handle_disk_swapping(&urls);
        assert!(result.is_err());
        assert!(matches!(
            result.unwrap_err(),
            MemoryError::MemoryLimitExceeded(_)
        ));
    }

    #[cfg_attr(miri, ignore)] // 525-URL loop hangs under Miri (100x slowdown makes test exceed timeout)
    #[test]
    fn test_ensure_within_budget_bounds_aggregate() {
        let manager = MemoryManager::with_memory_limit(1); // 1MB limit

        // Under the budget: 400 URLs * 2000 bytes = 800,000 bytes < 1 MiB
        let under: Vec<SitemapUrl> = (0..400)
            .map(|i| SitemapUrl::new(Url::parse(&format!("https://example.com/p{i}")).unwrap()))
            .collect();
        assert!(manager.ensure_within_budget(&under).is_ok());

        // Over the budget: 600 URLs * 2000 bytes = 1,200,000 bytes >= 1 MiB
        let over: Vec<SitemapUrl> = (0..600)
            .map(|i| SitemapUrl::new(Url::parse(&format!("https://example.com/p{i}")).unwrap()))
            .collect();
        assert!(matches!(
            manager.ensure_within_budget(&over),
            Err(MemoryError::MemoryLimitExceeded(1))
        ));
    }
}
