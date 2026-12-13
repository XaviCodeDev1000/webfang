//! Bounds of the session-jar store: cap, release, size and expiry.
//!
//! The store is a data structure, so its tests read its own interface
//! (`live_jars`, `cookie_count`, `jar_for`); the scope's end-to-end behavior is
//! pinned on the wire by `tests/cookie_jar_session_test.rs`.

#![cfg_attr(
    test,
    allow(clippy::unwrap_used, clippy::expect_used, clippy::disallowed_methods)
)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use super::*;
use crate::domain::clock::MockClock;

/// A URL for the fixture host; the store only ever filters cookies by it.
const HOST: &str = "https://example.com/";

/// Limits with only the field under test changed.
fn limits(max_jars: usize) -> SessionJarLimits {
    SessionJarLimits {
        max_jars,
        ..SessionJarLimits::default()
    }
}

fn add(jar: &Jar, cookies: &[(&str, &str)]) {
    for (name, value) in cookies {
        jar.add(format!("{name}={value}"), HOST);
    }
}

/// The cookie names a request to [`HOST`] would carry, sorted.
fn offered(jar: &Jar) -> Vec<String> {
    let mut names: Vec<String> = jar
        .matches(HOST)
        .map(|cookie| cookie.name().to_string())
        .collect();
    names.sort();
    names
}

/// A store on a mock clock, with a 30s idle window.
fn store_on_clock(clock: &MockClock) -> SessionJarStore {
    SessionJarStore::with_clock(
        SessionJarLimits {
            idle_ttl: Duration::from_secs(30),
            ..SessionJarLimits::default()
        },
        clock.handle(),
    )
}

#[test]
fn the_defaults_mirror_the_transports_own_session_bounds() {
    let limits = SessionJarLimits::default();
    assert_eq!(limits.max_jars, DEFAULT_MAX_SESSION_JARS);
    assert_eq!(limits.idle_ttl.as_secs(), DEFAULT_SESSION_JAR_IDLE_TTL_SECS);
    // rmcp's SessionConfig::DEFAULT_KEEP_ALIVE: a session idle that long is
    // already reaped, so its jar must not outlive it.
    assert_eq!(limits.idle_ttl.as_secs(), 300);
    assert!(limits.max_cookies_per_jar > 0);
    assert!(limits.max_cookie_bytes_per_jar > 0);
}

#[test]
fn each_session_gets_its_own_jar() {
    let store = SessionJarStore::with_defaults();

    let first = store.jar_for("session-a", None, HOST);
    add(&first, &[("a", "1")]);
    let second = store.jar_for("session-b", None, HOST);

    assert_eq!(store.cookie_count("session-a"), Some(1));
    assert_eq!(store.cookie_count("session-b"), Some(0));
    assert!(second.is_empty(), "a new session starts with no cookies");
    assert_eq!(store.live_jars(), 2);
}

#[test]
fn a_repeated_lookup_returns_the_same_jar() {
    let store = SessionJarStore::with_defaults();
    let jar = store.jar_for("session-a", None, HOST);
    add(&jar, &[("a", "1")]);

    let again = store.jar_for("session-a", None, HOST);

    assert_eq!(
        store.cookie_count("session-a"),
        Some(1),
        "the second lookup must not replace the jar"
    );
    assert_eq!(offered(&again), vec!["a".to_owned()]);
}

#[test]
fn the_seed_is_applied_once_at_creation_and_only_for_its_host() {
    let store = SessionJarStore::with_defaults();
    let seed = Jar::default();
    seed.add("seed=1", HOST);

    let jar = store.jar_for("session-a", Some(&seed), HOST);
    jar.add("site=2", HOST);
    // A later request on the same session must not re-apply the seed over what
    // the site has since set.
    let again = store.jar_for("session-a", Some(&seed), HOST);

    assert_eq!(offered(&again), vec!["seed".to_owned(), "site".to_owned()]);
    assert_eq!(
        store
            .jar_for("session-b", Some(&seed), "https://other.example.org/")
            .len(),
        0,
        "a seed for one host never leaks to another"
    );
}

#[test]
fn dropping_the_lease_releases_the_sessions_jar() {
    let store = Arc::new(SessionJarStore::with_defaults());
    let lease = store.lease("session-a");
    let jar = store.jar_for(lease.session(), None, HOST);
    add(&jar, &[("a", "1")]);
    assert_eq!(store.live_jars(), 1);

    drop(lease);

    assert_eq!(
        store.live_jars(),
        0,
        "the session's jar is gone with its lease"
    );
    assert_eq!(store.cookie_count("session-a"), None);
}

#[test]
fn releasing_an_unknown_session_reports_nothing_was_live() {
    let store = SessionJarStore::with_defaults();
    assert!(!store.release("never-seen"));
    store.jar_for("session-a", None, HOST);
    assert!(store.release("session-a"));
    assert!(!store.release("session-a"));
}

#[test]
fn the_cap_evicts_the_least_recently_used_jar() {
    let store = SessionJarStore::with_limits(limits(2));

    store.jar_for("session-a", None, HOST);
    store.jar_for("session-b", None, HOST);
    // Touch `session-a` WITHOUT advancing real time: the store's ordering is
    // decided by the last use it records, so a second access is the only
    // evidence available and the clock is monotonic in production.
    store.jar_for("session-a", None, HOST);
    store.jar_for("session-c", None, HOST);

    assert_eq!(store.live_jars(), 2, "the cap holds");
    assert!(
        store.cookie_count("session-b").is_none(),
        "the least recently used jar is the one evicted"
    );
    assert!(store.cookie_count("session-a").is_some());
    assert!(store.cookie_count("session-c").is_some());
}

#[test]
fn the_idle_window_expires_an_untouched_jar_and_keeps_a_used_one() {
    let clock = MockClock::new(Instant::now());
    let store = store_on_clock(&clock);
    let jar = store.jar_for("session-a", None, HOST);
    add(&jar, &[("a", "1")]);

    // A request every 20s keeps the jar inside the 30s window.
    for _ in 0..4 {
        clock.advance(Duration::from_secs(20));
        store.jar_for("session-a", None, HOST);
    }
    assert_eq!(store.live_jars(), 1);
    assert_eq!(store.cookie_count("session-a"), Some(1));

    // Then the caller goes quiet for longer than the window.
    clock.advance(Duration::from_secs(31));
    assert_eq!(store.live_jars(), 0, "an idle session's jar expires");
    let fresh = store.jar_for("session-a", None, HOST);
    assert!(
        fresh.is_empty(),
        "the session that comes back starts with no cookies"
    );
}

#[test]
fn the_size_cap_keeps_the_newest_cookies() {
    let store = SessionJarStore::with_limits(SessionJarLimits {
        max_cookies_per_jar: 2,
        ..SessionJarLimits::default()
    });
    let jar = store.jar_for("session-a", None, HOST);
    add(&jar, &[("a", "1"), ("b", "2"), ("c", "3")]);

    store.trim("session-a");

    assert_eq!(store.cookie_count("session-a"), Some(2));
    // Read the jar the store hands out NOW, never the `Arc` captured before the
    // trim: a rebuild publishes a replacement jar, so only the store's current
    // one is what a request of this session would actually get.
    let kept = store.jar_for("session-a", None, HOST);
    assert_eq!(
        offered(&kept),
        vec!["b".to_owned(), "c".to_owned()],
        "the cookie the site set last survives the trim"
    );
}

#[test]
fn the_byte_cap_drops_the_oldest_cookies_until_it_holds() {
    let store = SessionJarStore::with_limits(SessionJarLimits {
        max_cookie_bytes_per_jar: 12,
        ..SessionJarLimits::default()
    });
    let jar = store.jar_for("session-a", None, HOST);
    add(&jar, &[("wide", "0123456789"), ("ok", "1")]);

    store.trim("session-a");

    let kept = store.jar_for("session-a", None, HOST);
    assert_eq!(
        offered(&kept),
        vec!["ok".to_owned()],
        "the oversized oldest cookie is dropped, the small newest one stays"
    );
}

#[test]
fn a_single_cookie_over_the_byte_cap_empties_the_jar_instead_of_keeping_it() {
    let store = SessionJarStore::with_limits(SessionJarLimits {
        max_cookie_bytes_per_jar: 4,
        ..SessionJarLimits::default()
    });
    let jar = store.jar_for("session-a", None, HOST);
    add(&jar, &[("wide", "0123456789")]);

    store.trim("session-a");

    let kept = store.jar_for("session-a", None, HOST);
    assert_eq!(
        offered(&kept),
        Vec::<String>::new(),
        "no cookie may survive above the cap: the bound is a hard one"
    );
}

#[test]
fn a_rebuilt_jar_is_published_already_populated_and_never_emptied_in_place() {
    // Pins the L4 close of #3132: `trim` must never clear the live jar.
    // `wreq::cookie::Jar` locks per operation, so `clear()` followed by `add()`
    // are two separate critical sections, and a request that already holds the
    // shared `Arc<Jar>` could read it EMPTY in between -- going out with no
    // session cookies at all. A rebuild therefore publishes a NEW jar that
    // already holds the survivors, and leaves the jar the session was using
    // whole; a holder of the old `Arc` only loses the shared jar, never a
    // populated one.
    let store = SessionJarStore::with_limits(SessionJarLimits {
        max_cookies_per_jar: 1,
        ..SessionJarLimits::default()
    });
    let live = store.jar_for("session-a", None, HOST);
    // A host the store never saw, which is what a redirect hop looks like: its
    // cookie cannot be named, and that is the only way into the rebuild.
    live.add("stray=1", "https://unrecorded.test/");
    add(&live, &[("kept", "1")]);

    store.trim("session-a");

    let published = store.jar_for("session-a", None, HOST);
    assert!(
        !Arc::ptr_eq(&live, &published),
        "the rebuild must publish a new jar, not refill the live one in place"
    );
    assert_eq!(
        offered(&published),
        vec!["kept".to_owned()],
        "the jar the store now hands out is already populated with exactly the survivors"
    );
    assert_eq!(
        store.cookie_count("session-a"),
        Some(1),
        "the store tracks the rebuilt jar, not the one it replaced"
    );
    assert_eq!(
        live.len(),
        2,
        "the jar a request took before the trim is never emptied: neither cookie was cleared"
    );
}

/// #3295: an insert through the `Arc` an in-flight request still holds,
/// landing AFTER `trim`, must not push the tracked jar back over its bound.
///
/// The response cookies are stored by `wreq` into the jar the request was
/// handed, outside this store's mutex, so the insert cannot be serialised
/// directly. The close is identity: a dropping trim publishes a REBUILT jar,
/// so a raced insert lands in a superseded jar the store no longer tracks.
/// The old in-place narrowing kept the same `Arc` tracked, and this exact
/// insert left it over the cap until the next request's trim.
#[test]
fn issue_3295_insert_after_trim_does_not_survive_into_the_tracked_jar() {
    let store = SessionJarStore::with_limits(SessionJarLimits {
        max_cookies_per_jar: 2,
        ..SessionJarLimits::default()
    });
    let inflight = store.jar_for("session-a", None, HOST);
    add(&inflight, &[("a", "1"), ("b", "2"), ("c", "3")]);

    store.trim("session-a");
    assert_eq!(
        store.cookie_count("session-a"),
        Some(2),
        "the trim itself brings the jar inside its bound"
    );

    // The in-flight request's response lands only now, through the Arc it
    // took before the trim.
    add(&inflight, &[("d", "4"), ("e", "5")]);

    assert_eq!(
        store.cookie_count("session-a"),
        Some(2),
        "an insert into the superseded jar must not resurrect over-cap state \
         in the jar the store tracks"
    );
    let published = store.jar_for("session-a", None, HOST);
    assert_eq!(
        offered(&published),
        vec!["b".to_owned(), "c".to_owned()],
        "the raced inserts are orphaned with the superseded jar, never offered"
    );
}

/// #3295: inserts racing a trim — landing while it runs — must never leave
/// the tracked jar over its bound when the trim returns.
///
/// A worker thread keeps inserting through the pre-trim `Arc` (the shape of
/// concurrent in-flight responses) while the main thread trims. With
/// in-place narrowing the tracked jar is the raced jar itself, so inserts
/// after the snapshot survive the trim over cap; with a published rebuild
/// they land in the orphan and the tracked jar is the bounded rebuild.
#[test]
fn issue_3295_insert_during_trim_respects_the_bound() {
    let store = Arc::new(SessionJarStore::with_limits(SessionJarLimits {
        max_cookies_per_jar: 2,
        ..SessionJarLimits::default()
    }));
    let inflight = store.jar_for("session-a", None, HOST);
    add(&inflight, &[("a", "1"), ("b", "2"), ("c", "3")]);

    // The inserter thread plays an in-flight response stream: a batch lands
    // before the trim, a second batch lands after it, both through the Arc
    // taken before either. Channels sequence the batches so the interleaving
    // is exact — no sleeps, no volume races.
    let raced = Arc::clone(&inflight);
    let (batch1_done_tx, batch1_done_rx) = std::sync::mpsc::channel::<()>();
    let (trim_done_tx, trim_done_rx) = std::sync::mpsc::channel::<()>();
    let inserter = std::thread::spawn(move || {
        add(
            &raced,
            &[("r0", "x"), ("r1", "x"), ("r2", "x"), ("r3", "x")],
        );
        batch1_done_tx.send(()).expect("main thread is listening");
        trim_done_rx.recv().expect("main thread signals the trim");
        add(
            &raced,
            &[("s0", "x"), ("s1", "x"), ("s2", "x"), ("s3", "x")],
        );
    });

    batch1_done_rx.recv().expect("first batch landed");
    store.trim("session-a");
    trim_done_tx.send(()).expect("inserter is listening");
    inserter.join().expect("inserter thread must finish");

    let tracked = store.cookie_count("session-a");
    assert!(
        matches!(tracked, Some(count) if count <= 2),
        "when trim returns the tracked jar is inside its bound, raced \
         inserts notwithstanding: {tracked:?}"
    );
    let published = store.jar_for("session-a", None, HOST);
    assert_eq!(
        offered(&published),
        vec!["r2".to_owned(), "r3".to_owned()],
        "the trim kept the newest cookies of its snapshot; the batch that \
         landed after it went to the superseded jar"
    );
}

/// #3295 (clear window, preserved): an insert through a released session's
/// old `Arc` must not survive the scope change — the next jar for the same
/// session starts empty and never carries the raced cookie.
#[test]
fn issue_3295_insert_after_release_does_not_survive_the_scope_change() {
    let store = SessionJarStore::with_defaults();
    let inflight = store.jar_for("session-a", None, HOST);
    add(&inflight, &[("a", "1")]);

    assert!(store.release("session-a"), "the scope change drops the jar");
    // A response still in flight lands after the release.
    add(&inflight, &[("raced", "1")]);

    let fresh = store.jar_for("session-a", None, HOST);
    assert_eq!(
        store.cookie_count("session-a"),
        Some(0),
        "the raced insert went to the released jar, not the new one"
    );
    assert!(
        offered(&fresh).is_empty(),
        "no cookie from before the scope change is offered again"
    );
}

#[test]
fn trimming_an_unknown_session_is_a_no_op() {
    let store = SessionJarStore::with_defaults();
    store.trim("never-seen");
    assert_eq!(store.live_jars(), 0);
}

#[test]
fn the_store_exposes_the_limits_it_enforces() {
    let store = SessionJarStore::with_limits(limits(7));
    assert_eq!(store.limits().max_jars, 7);
}
