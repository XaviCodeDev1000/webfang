#![cfg(feature = "crash-injection")]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

//! The abandoned-bytes ledger keys on the artifact's canonical path and
//! renders the spelling the caller used (#3292, Windows rendering).
//!
//! Two invariants, both measured here:
//!
//! 1. IDENTITY — a refusal armed through one spelling of a path is found
//!    through another spelling of the SAME path. `ledger_key` canonicalizes
//!    exactly so that two spellings agree, and the records and clears that
//!    depend on it must keep working.
//! 2. RENDERING — the refusal names the spelling the caller passed, never the
//!    canonical one. On Windows `std::fs::canonicalize` rewrites a path into
//!    extended-length syntax (`\\?\C:\...`), which the standard library
//!    documents as incompatible with other applications when written out. An
//!    operator reading a refusal must see the path they configured, so the
//!    canonical form may key the map and must never reach the message.
//!
//! Both were live: the first held all along, and the second failed on every
//! Windows job since #3316, because the message carried the canonical form
//! while four assertions compared against the caller's spelling.

use std::fs;
use tempfile::TempDir;
use webfang_core::application::abandoned_bytes::arm_failing_backup;
use webfang_core::application::crawler::checkpoint::CrawlCheckpoint;
use webfang_core::{BincodeCheckpoint, CheckpointStore};

/// A torn envelope: long enough to clear the checksum header, so the reader
/// refuses the bytes rather than failing to parse them.
const ABANDONED_BYTES: &[u8] = b"\x00\x00\x00\x00{{{{not json at all, torn envelope";

#[cfg(unix)]
#[test]
fn refusal_survives_a_second_spelling_and_renders_the_recorded_one() {
    // A second name for the same artifact. A symlink is the only portable way
    // to give one file two spellings on unix; the invariant under test is about
    // the path, not about symlinks, and the canonical key is what makes both
    // spellings resolve to the same ledger entry.
    let dir = TempDir::new().expect("temp dir");
    let real = dir.path().join("crawl_checkpoint_ab12.json");
    let alias = dir.path().join("alias");
    std::os::unix::fs::symlink(dir.path(), &alias).expect("alias directory");

    let recorded = alias.join("crawl_checkpoint_ab12.json");
    let queried = real.clone();

    fs::write(&recorded, ABANDONED_BYTES).expect("seed the artifact through its alias");

    // The backup fails, so the bytes are recorded as abandoned — and the
    // CANONICAL key is the real path, not the alias this write arrived through.
    let _fuse = arm_failing_backup(&recorded);
    let store = BincodeCheckpoint::new();
    assert!(
        store.load(&recorded).is_none(),
        "the seeded bytes must be unreadable so the reader refuses them"
    );

    // Identity: querying through the OTHER spelling still refuses, because the
    // ledger key is canonical and both spellings agree on it.
    let error = store
        .save(&CrawlCheckpoint::new(), &queried)
        .expect_err("a refusal armed through one spelling must be found through another");
    let message = error.to_string();

    assert!(
        message.contains("never backed up"),
        "the refusal says why: {message}"
    );
    // Rendering: the message names the spelling that was RECORDED, which is the
    // alias this test wrote through. If it rendered the canonical key instead,
    // this assertion fails — and on Windows it did, with the extended-length
    // prefix, on every run since #3316.
    assert!(
        message.contains(&recorded.display().to_string()),
        "the refusal names the spelling that was recorded: {message}"
    );
    assert!(
        !message.contains(&queried.display().to_string()),
        "the refusal must not silently render the queried spelling: {message}"
    );
    // The bytes survive: a refusal that destroys them would be worse than none.
    assert_eq!(
        fs::read(&real).expect("the artifact survives the refused save"),
        ABANDONED_BYTES,
        "the refused save must not touch the bytes it refused to overwrite"
    );
}

#[cfg(not(unix))]
#[test]
fn refusal_names_the_recorded_spelling_without_aliases() {
    // On platforms without symlink the identity half is covered by the existing
    // unit tests; the rendering half does not need an alias, so it is pinned
    // directly: the message must name the path the caller passed.
    let dir = TempDir::new().expect("temp dir");
    let artifact = dir.path().join("crawl_checkpoint_ab12.json");
    fs::write(&artifact, ABANDONED_BYTES).expect("seed the artifact");

    let _fuse = arm_failing_backup(&artifact);
    let store = BincodeCheckpoint::new();
    assert!(
        store.load(&artifact).is_none(),
        "the reader refuses the bytes"
    );

    let error = store
        .save(&CrawlCheckpoint::new(), &artifact)
        .expect_err("a failed backup must refuse the next write");
    let message = error.to_string();

    assert!(
        message.contains("never backed up"),
        "the refusal says why: {message}"
    );
    assert!(
        message.contains(&artifact.display().to_string()),
        "the refusal names the path it protects: {message}"
    );
    assert_eq!(
        fs::read(&artifact).expect("the artifact survives"),
        ABANDONED_BYTES
    );
}
