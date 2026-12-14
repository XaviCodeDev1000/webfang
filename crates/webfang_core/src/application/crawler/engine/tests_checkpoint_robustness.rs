//! The checkpoint path's failure surface (#3163).
//!
//! Two contracts live here, both about a checkpoint save/restore that fails
//! without saying so:
//!
//! - a poisoned lock on the restore path must still deliver the persisted
//!   state (AGENTS.md: recover with `PoisonError::into_inner()`),
//! - a checkpoint WRITE that fails must be observable and must never be
//!   reported as a successful write.

use super::super::tests_common::session_engine;
use super::super::*;
use crate::application::crawler::checkpoint::BannedDomain;
use url::Url;

/// Poison `lock` the way production poisons it: a panic while a write guard is
/// held. The test recovers the poison with the same rule production uses.
fn poison<T>(lock: &Arc<RwLock<T>>)
where
    T: Default + Send + Sync + 'static,
{
    let shared = Arc::clone(lock);
    let _ = std::thread::spawn(move || {
        let mut guard = shared.write().expect("test lock is fresh");
        *guard = T::default();
        panic!("poison the lock (#3163)");
    })
    .join();
}

/// A poisoned banned-domain lock must not swallow the bans a checkpoint asked
/// to restore.
///
/// `restore_banned` wrote through `if let Ok(mut banned) = ..` and then logged
/// "Restored N banned domains" unconditionally: on poison the log claimed a
/// restore that never happened and the WAF-banned domains came back to life on
/// every resumed run.
#[tokio::test]
#[cfg_attr(
    miri,
    ignore = "btls-sys FFI (wreq Client via session_engine) not supported by Miri: TLS_method"
)]
async fn issue_3163_poisoned_banned_domains_still_restore_the_checkpoint_bans() {
    let seed = Url::parse("http://127.0.0.1:9/").expect("valid seed URL");
    let mut engine = session_engine(CrawlerConfig::builder(seed).build());
    poison(&engine.banned_domains);

    let mut checkpoint = CrawlCheckpoint::new();
    checkpoint.banned_domains = vec![BannedDomain {
        domain: "waf.example.com".to_string(),
        banned_until: None,
        reason: "WAF challenge".to_string(),
    }];
    engine.checkpoint_state = Some(checkpoint);
    engine.restore_checkpoint_state();

    let restored = engine
        .banned_domains
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    assert_eq!(
        restored.len(),
        1,
        "a poisoned lock must not drop the persisted bans: {restored:?}"
    );
    assert_eq!(restored[0].domain, "waf.example.com");
}

/// #3136 site 4: a poisoned banned-domain lock must not swallow the domains
/// handed to `with_banned_domains` at build time.
///
/// That builder wrote through `if let Ok(..)`, so on poison the domains a
/// caller explicitly restored were silently absent from the run. Production
/// now recovers with `PoisonError::into_inner()`; this pins the recovery so
/// the site is covered by the same poison-injection rule as its siblings.
#[tokio::test]
#[cfg_attr(
    miri,
    ignore = "btls-sys FFI (wreq Client via session_engine) not supported by Miri: TLS_method"
)]
async fn issue_3136_poisoned_banned_domains_still_restore_via_with_banned_domains() {
    let seed = Url::parse("http://127.0.0.1:9/").expect("valid seed URL");
    let engine = session_engine(CrawlerConfig::builder(seed).build());
    poison(&engine.banned_domains);

    let engine = engine.with_banned_domains(vec![BannedDomain {
        domain: "waf.example.com".to_string(),
        banned_until: None,
        reason: "WAF challenge".to_string(),
    }]);

    let restored = engine
        .banned_domains
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    assert_eq!(
        restored.len(),
        1,
        "a poisoned lock must not drop the restored bans: {restored:?}"
    );
    assert_eq!(restored[0].domain, "waf.example.com");
}

/// #3136 site 6: a poisoned banned-domain lock must not erase the bans from
/// the checkpoint snapshot.
///
/// `build_checkpoint_state` read the list through
/// `.read().map(clone).unwrap_or_default()`: on poison the checkpoint
/// persisted an EMPTY banned list while the run kept crawling under the
/// bans, so a resume resurrected every WAF-banned domain. Production now
/// recovers with `PoisonError::into_inner()`; this pins it.
#[tokio::test]
#[cfg_attr(
    miri,
    ignore = "btls-sys FFI (wreq Client via session_engine) not supported by Miri: TLS_method"
)]
async fn issue_3136_poisoned_banned_domains_still_reach_the_checkpoint() {
    let seed = Url::parse("http://127.0.0.1:9/").expect("valid seed URL");
    let engine = session_engine(CrawlerConfig::builder(seed).build());

    // Poison the way production poisons it, but leave a ban IN the list: a
    // panic while the write guard is held, after the ban landed.
    let banned_domains = Arc::clone(&engine.banned_domains);
    let _ = std::thread::spawn(move || {
        let mut guard = banned_domains.write().expect("test lock is fresh");
        guard.push(BannedDomain {
            domain: "waf.example.com".to_string(),
            banned_until: None,
            reason: "WAF challenge".to_string(),
        });
        panic!("poison the banned-domain list (#3136)");
    })
    .join();

    let checkpoint = engine.build_checkpoint_state().await;

    assert_eq!(
        checkpoint.banned_domains.len(),
        1,
        "a poisoned lock must not erase the bans from the checkpoint: {:?}",
        checkpoint.banned_domains
    );
    assert_eq!(checkpoint.banned_domains[0].domain, "waf.example.com");
}

/// #3163 (finding 3): a mid-batch save failure is observable and non-fatal.
///
/// `persist_checkpoint` discarded the `Result` and `log_checkpoint_save` only
/// logged: nothing reached the loop or `run()`, so a crawl whose every periodic
/// save failed looked identical to one that checkpointed cleanly. It stays
/// non-fatal deliberately — a full disk must not throw away pages the crawl
/// already produced — but it is now counted, and the count travels to the close
/// event.
#[tokio::test]
#[cfg_attr(
    miri,
    ignore = "btls-sys FFI (wreq Client via session_engine) not supported by Miri: TLS_method"
)]
async fn issue_3163_mid_batch_checkpoint_write_failure_is_observable() {
    use super::super::tests_checkpoint::checkpoint_session_engine;

    let tmp = tempfile::TempDir::new().expect("tempdir");
    let dir = tmp.path().join("checkpoints");
    std::fs::create_dir(&dir).expect("checkpoint dir");
    let seed = Url::parse("http://127.0.0.1:9/").expect("valid seed URL");
    let engine = checkpoint_session_engine(CrawlerConfig::builder(seed).build(), &dir, 100);
    // Mid-run the directory stops being a directory: every later save fails.
    std::fs::remove_dir(&dir).expect("empty checkpoint dir");
    std::fs::write(&dir, b"not a directory").expect("blocker file");

    let saved = engine.save_checkpoint().await;

    assert!(!saved, "a save that failed must report itself as failed");
    assert_eq!(
        engine.checkpoint_write_failures(),
        1,
        "the failure must be counted instead of swallowed"
    );
}

/// #3163 (finding 5): the close event counts the close write it reports.
///
/// `checkpoint_save_failures` counted only the saves the ENGINE performs
/// itself, so a run whose close-time write failed logged
/// `checkpoint_action = "failed"` beside `checkpoint_save_failures = 0` — two
/// facts that contradict each other inside the same event.
#[tokio::test]
#[cfg_attr(
    miri,
    ignore = "btls-sys FFI (wreq Client via session_engine) not supported by Miri: TLS_method"
)]
async fn issue_3163_close_write_failure_is_counted_in_the_close_event() {
    use crate::application::crawler::session::{CheckpointAction, SessionClose};
    use crate::infrastructure::observability::test_log_capture::LogBuffer;

    let seed = Url::parse("http://127.0.0.1:9/").expect("valid seed URL");
    let engine = session_engine(CrawlerConfig::builder(seed).build());
    let failed = SessionClose {
        run_label: "seed".to_string(),
        action: CheckpointAction::WriteFailed,
    };

    let logs = LogBuffer::run(|| engine.log_session_close(&failed, 1));
    let text = logs.text();

    assert!(
        text.contains("checkpoint_save_failures=1"),
        "the failed close write must be in the count the event reports: {text}"
    );

    let written = SessionClose {
        run_label: "seed".to_string(),
        action: CheckpointAction::Write,
    };
    let logs = LogBuffer::run(|| engine.log_session_close(&written, 1));

    assert!(
        logs.text().contains("checkpoint_save_failures=0"),
        "a close write that reached the disk adds nothing to the count: {}",
        logs.text()
    );
}
