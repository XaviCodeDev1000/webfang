//! Checkpoint persistence for crawl state — Application layer
//!
//! Saves and loads crawl state (visited URLs, pages crawled, banned domains).
//! The queued frontier is persisted only up to the run's own `max_pages` bound
//! — see `CrawlCheckpoint::queued`.
//! using JSON serialization with CRC32 integrity checks and atomic writes.
//!
//! # Scope — PersistenceMode unification (persistencemode-5c / #980)
//!
//! `CrawlCheckpoint` / `BincodeCheckpoint` (JSON+CRC32, `version:u32`,
//! `checkpoint_interval=100`) is the engine crash-resume mechanism. Since
//! `persistencemode-5c` the CLI wires it via the domain control-plane
//! `PersistenceMode` (`domain/persistence.rs`) — `Engine::with_persistence`
//! gates `with_checkpoint` when the resolved mode is `Checkpoint` or `Full`.
//! The export resume path (`StateStore` → `RecordStore v2`) and the engine
//! checkpoint path remain separate files/formats (no combined envelope).
//!
//! # Design Decisions
//!
//! - **Sealed trait pattern** (`api-sealed-trait`): Prevents external implementations
//!   that could violate atomicity or integrity invariants.
//! - **File format**: `[4 bytes CRC32][JSON payload]` — simple, verifiable, human-readable.
//! - **Atomic write**: serialize → write to `.tmp` → `fs::rename` to final path.
//! - **Integrity**: CRC32 of payload stored as header; load verifies before deserializing.
//! - **Generic state**: Accepts any `Serialize + Deserialize` type, not just a fixed struct.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tracing::{debug, info, instrument, warn};

// ---------------------------------------------------------------------------
// Sealed trait
// ---------------------------------------------------------------------------

mod private {
    pub trait Sealed {}
}

/// The atomic write path — `[CRC32][JSON]` → `.tmp` → `sync_all` → `rename`.
mod write;

// ---------------------------------------------------------------------------
// BannedDomain — a domain temporarily banned due to WAF or rate-limiting
// ---------------------------------------------------------------------------

/// A domain temporarily banned due to WAF or rate-limiting.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct BannedDomain {
    /// The banned domain (e.g. "example.com").
    pub domain: String,
    /// When the ban expires (`None` = until restart); chrono's RFC 3339 `Z` on the wire.
    #[serde(default, with = "crate::domain::timestamp::rfc3339_z_serde::option")]
    pub banned_until: Option<Timestamp>,
    /// Reason for the ban (e.g. "WAF challenge", "rate limit exceeded").
    pub reason: String,
}

// ---------------------------------------------------------------------------
// CheckpointPath — path helper for checkpoint files
// ---------------------------------------------------------------------------

/// Path helper for checkpoint files.
#[derive(Debug, Clone)]
pub struct CheckpointPath {
    base_dir: PathBuf,
}

impl CheckpointPath {
    /// Create a new `CheckpointPath` for the given base directory.
    pub fn new(base_dir: impl Into<PathBuf>) -> Self {
        Self {
            base_dir: base_dir.into(),
        }
    }

    /// Get the checkpoint file path.
    ///
    /// Legacy unscoped path (`crawl_checkpoint.json`) — kept for backward
    /// compatibility (pre-F-01 checkpoints, existing tests). New crawls must
    /// use [`file_for_seed`](Self::file_for_seed) so concurrent `--resume`
    /// runs for different sites sharing one base dir cannot collide.
    #[must_use]
    pub fn file(&self) -> PathBuf {
        self.base_dir.join("crawl_checkpoint.json")
    }

    /// Scoped checkpoint file for one seed URL (F-01).
    ///
    /// The file name embeds a stable hash of the seed URL
    /// (`crawl_checkpoint_<16-hex>.json`), so concurrent `--resume` runs for
    /// different sites sharing one `--state-dir` read and write disjoint
    /// files. Deterministic: the same seed always maps to the same name.
    #[instrument(fields(base_dir = %self.base_dir.display()))]
    #[must_use]
    pub fn file_for_seed(&self, seed_url: &str) -> PathBuf {
        self.base_dir
            .join(format!("crawl_checkpoint_{}.json", seed_hash(seed_url)))
    }

    /// Ensure the base directory exists.
    ///
    /// # Errors
    ///
    /// Returns `Err` if the directory cannot be created.
    pub fn ensure_dir(&self) -> Result<(), String> {
        std::fs::create_dir_all(&self.base_dir)
            .map_err(|e| format!("failed to create checkpoint dir: {e}"))
    }
}

// ---------------------------------------------------------------------------
// CrawlCheckpoint — the serializable state
// ---------------------------------------------------------------------------

/// The checkpoint schema version this build writes and will resume from.
pub const CURRENT_CHECKPOINT_VERSION: u32 = 2;

/// Default checkpoint version for forward-compatible schema evolution.
///
/// Applied when a payload omits `version` entirely, i.e. it predates version
/// tracking. That is a superseded schema, so it is discarded like any other
/// stale version rather than assumed current.
fn default_version() -> u32 {
    1
}

/// Serializable crawl state for checkpoint persistence.
///
/// `visited`, the bounded frontier, the page counter, and the banned-domain
/// list. The frontier is capped at the run's own `max_pages` (#1234 / F-39): a
/// SIGINT on a link-dense page used to write ~4955 queued URLs against 49
/// visited, and the next `--resume` drained that stale list first because
/// `max_pages` was never part of the checkpoint.
/// Fields use `#[serde(default)]` for forward-compatible schema evolution.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CrawlCheckpoint {
    /// URLs already handed to a worker. "Dispatched", NOT "fully processed":
    /// `CrawlScheduler::next_url` records a URL here when it is dispatched,
    /// before the worker has fetched anything, so this set cannot be read as
    /// "this page is done". A resume re-drives every visited URL that is not
    /// in [`Self::settled`], because a page still in memory when the process
    /// died was never exported (#3079).
    #[serde(default)]
    pub visited: HashSet<String>,
    /// URLs whose outcome is PERMANENT, so a resume must not retry them: a 4xx
    /// other than 408/429, an invalid URL, a URL refused by robots, or an
    /// unsupported content type. Everything absent here is re-driven on
    /// resume — the only safe reading of a dispatch-marked `visited` set
    /// (#3079). Adding the field keeps version 2: it is `serde(default)`, so a
    /// payload written by an older run loads with an empty set and simply
    /// re-drives more, never less.
    #[serde(default)]
    pub settled: HashSet<String>,
    /// Transient-failure count per URL (#3314): runs that already failed
    /// this URL transiently. At the configured bound
    /// (`CrawlerConfig::max_transient_attempts`, default
    /// `DEFAULT_MAX_TRANSIENT_ATTEMPTS`) a resume stops re-driving it
    /// (settled at restore). Absent is zero; `serde(default)` keeps
    /// version 2, like `settled`.
    #[serde(default)]
    pub transient_attempts: HashMap<String, u32>,
    /// URLs discovered but not yet processed, truncated to the run's own
    /// `max_pages` budget when written.
    ///
    /// An execution artefact, not a map of the site. Before #1234 this held the
    /// entire BFS frontier: one SIGINT on a link-dense page wrote ~4955 queued
    /// URLs against 49 visited, and the next `--resume` drained that stale list
    /// first because `max_pages` was never part of the checkpoint. The bound is
    /// the budget the run already set for itself, so nothing the crawl could
    /// still reach is ever dropped.
    #[serde(default)]
    pub queued: Vec<String>,
    /// Number of pages successfully crawled.
    #[serde(default)]
    pub pages_crawled: u64,
    /// Domains currently banned due to WAF or rate limiting.
    #[serde(default)]
    pub banned_domains: Vec<BannedDomain>,
    /// Checkpoint schema version for forward compatibility.
    #[serde(default = "default_version")]
    pub version: u32,
}

impl CrawlCheckpoint {
    /// Create a new empty checkpoint.
    #[must_use]
    pub fn new() -> Self {
        Self {
            visited: HashSet::new(),
            settled: HashSet::new(),
            transient_attempts: HashMap::new(),
            queued: Vec::new(),
            pages_crawled: 0,
            banned_domains: Vec::new(),
            version: CURRENT_CHECKPOINT_VERSION,
        }
    }
}

impl Default for CrawlCheckpoint {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for CrawlCheckpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Checkpoint(pages={}, visited={}, queued={})",
            self.pages_crawled,
            self.visited.len(),
            self.queued.len()
        )
    }
}

// ---------------------------------------------------------------------------
// CheckpointStore trait (sealed)
// ---------------------------------------------------------------------------

/// Trait for checkpoint persistence — save and load crawl state.
///
/// Sealed to prevent external implementations that might skip CRC32
/// verification or break atomic write guarantees.
pub trait CheckpointStore: private::Sealed {
    /// Save checkpoint state to persistent storage.
    ///
    /// # Errors
    ///
    /// Returns `Err` on serialization failure, on a refused write over bytes
    /// whose backup failed (#3292), or on an I/O error during write.
    fn save(&self, state: &CrawlCheckpoint, path: &Path) -> Result<(), String>;

    /// Load checkpoint state from persistent storage.
    ///
    /// Returns `None` if the file doesn't exist, is corrupted,
    /// or fails integrity checks.
    fn load(&self, path: &Path) -> Option<CrawlCheckpoint>;
}

// ---------------------------------------------------------------------------
// BincodeCheckpoint — the default implementation
// ---------------------------------------------------------------------------

/// Old checkpoint schema (pure JSON, no CRC32 header).
///
/// Used for loading checkpoints written by the previous infrastructure-layer
/// implementation. `visited` was a `Vec<String>` in the old format; we convert
/// to `HashSet` on load. Such a file never carries the current `version`, so
/// [`accept_version`] discards it — the shape is parsed only so the discard can
/// name the counts it held.
#[derive(Deserialize)]
struct OldCheckpointSchema {
    visited: Vec<String>,
    #[serde(default)]
    queued: Vec<String>,
    #[serde(default)]
    pages_crawled: u64,
    #[serde(default)]
    version: u32,
    #[serde(default)]
    banned_domains: Vec<BannedDomain>,
}

impl From<OldCheckpointSchema> for CrawlCheckpoint {
    fn from(old: OldCheckpointSchema) -> Self {
        Self {
            visited: old.visited.into_iter().collect(),
            // Superseded schema: no terminal verdicts; discarded by the version gate.
            settled: HashSet::new(),
            transient_attempts: HashMap::new(),
            queued: old.queued,
            pages_crawled: old.pages_crawled,
            banned_domains: old.banned_domains,
            version: old.version,
        }
    }
}

/// Checkpoint store using JSON serialization with CRC32 integrity.
///
/// File format: `[4-byte CRC32][JSON payload]`
///
/// Write path: serialize → write `.tmp` → atomic rename.
/// Read path: read full file → verify CRC32 → deserialize.
pub struct BincodeCheckpoint;

impl private::Sealed for BincodeCheckpoint {}

impl CheckpointStore for BincodeCheckpoint {
    #[instrument(skip(self, state), fields(path = %path.display()))]
    fn save(&self, state: &CrawlCheckpoint, path: &Path) -> Result<(), String> {
        // #3292: the read that abandoned this file could not back it up.
        if let Some(refusal) = crate::application::abandoned_bytes::unbacked_abandoned_bytes(path) {
            return Err(refusal.to_string());
        }
        // #3334: the pre-migration backup of this file failed, so the bytes
        // on disk are the only copy either. (Close-time deletion is a
        // different verdict: it spares only the unbacked kind — see close.rs.)
        if let Some(refusal) = crate::application::abandoned_bytes::backup_failed_bytes(path) {
            return Err(refusal.to_string());
        }
        // #3444: the same refusals persisted on disk (.bak-failed marker), so
        // a process restart cannot forget them and overwrite the only copy.
        if let Some(refusal) = crate::application::backup_policy::persistent_overwrite_refusal(path)
        {
            return Err(refusal);
        }
        let payload = serde_json::to_string(state)
            .map_err(|e| format!("checkpoint serialization failed: {e}"))?
            .into_bytes();

        // `[CRC32][payload]` → `<path>.tmp` → `sync_all` → `rename`. The writer
        // owns the tmp-file lifecycle, so EVERY failure arm cleans up (#3163).
        write::write_atomically(path, &payload)?;

        info!(
            "checkpoint saved: {} ({} bytes)",
            path.display(),
            payload.len()
        );

        Ok(())
    }

    #[instrument(skip(self), fields(path = %path.display()))]
    fn load(&self, path: &Path) -> Option<CrawlCheckpoint> {
        let data = read_path::read_checkpoint_bytes(path)?;
        read_path::verify_and_parse_checkpoint(&data, path)
    }
}

impl BincodeCheckpoint {
    /// Create a new BincodeCheckpoint store.
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

// ---------------------------------------------------------------------------
// Close-time IO helpers (P6-2 slice 2) — one implementation, two owners
// ---------------------------------------------------------------------------

mod close;
mod read_path;

pub(crate) use close::{
    delete_checkpoint_file, log_checkpoint_save, persist_checkpoint_state, CheckpointRemoval,
};

impl Default for BincodeCheckpoint {
    fn default() -> Self {
        Self::new()
    }
}

/// Stable scope hash for one seed URL (F-01): first 8 bytes of SHA-256 over
/// the seed, hex-encoded (16 chars). No IO, deterministic, collision-safe
/// for checkpoint file scoping.
#[must_use]
pub fn seed_hash(seed_url: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(seed_url.as_bytes());
    let digest = hasher.finalize();
    digest.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// Compute the `.tmp` path for atomic writes.
fn tmp_path_for(path: &Path) -> PathBuf {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    PathBuf::from(tmp)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "checkpoint/backup_refusal_tests.rs"]
mod backup_refusal_tests;
