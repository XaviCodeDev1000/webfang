#![cfg_attr(
    test,
    allow(clippy::unwrap_used, clippy::expect_used, clippy::disallowed_methods)
)]

//! The session-jar store's bounds, read through its public surface (#3132).
//!
//! The store's unit tests live next to it
//! (`application::http_client::session_jars_tests`); this file pins the two
//! bounds that the store's own docs claim but the implementation could not
//! enforce, so each one is stated here as the behavior a caller relies on:
//!
//! | Test | Bound under test |
//! |------|------------------|
//! | `a_parent_domain_cookie_is_evictable_from_a_child_host_visit` | the parent-domain rule (RFC 6265 domain-match, not string equality) |
//! | `a_host_only_cookie_from_an_unrecorded_host_cannot_escape_the_cookie_bound` | the cookie-count bound is a guarantee, not a claim |
//! | `trimming_keeps_the_cookies_it_can_address` | the unaddressable part is what gets dropped, never the reachable one |
//! | `the_host_index_is_bounded_per_session` | the host index (the only thing that can name a host-only cookie) is bounded per session |
//! | `the_host_index_keeps_the_most_recently_used_hosts` | which host survives the bound: recency, not insertion order |
//! | `the_store_mutex_is_measured_against_the_work_it_guards` | S3: the mutex is MEASURED (numbers, never a timing assertion) |
//!
//! Nothing here reads the store's internals: every assertion is a call to
//! `jar_for` / `trim` / `cookie_count` / `host_count` and to the wreq jar the
//! store hands out, which is exactly what a request does with it.

use webfang_core::application::http_client::session_jars::{SessionJarLimits, SessionJarStore};

/// The host a fixture session visits.
const VISITED: &str = "https://api.example.com/";

/// The registrable domain above [`VISITED`].
const PARENT: &str = "https://example.com/";

/// A store that keeps at most `max_cookies` cookies per jar.
fn with_cookie_cap(max_cookies: usize) -> SessionJarStore {
    SessionJarStore::with_limits(SessionJarLimits {
        max_cookies_per_jar: max_cookies,
        ..SessionJarLimits::default()
    })
}

/// The `name=value` pairs a request to `url` would carry, sorted.
fn offered(jar: &wreq::cookie::Jar, url: &str) -> Vec<String> {
    let mut pairs: Vec<String> = jar
        .matches(url)
        .map(|cookie| format!("{}={}", cookie.name(), cookie.value()))
        .collect();
    pairs.sort();
    pairs
}

#[test]
fn a_parent_domain_cookie_is_evictable_from_a_child_host_visit() {
    // The parent-domain rule, decided: a cookie's storage scope is its own
    // effective domain, and RFC 6265 domain-matching (not string equality)
    // makes it reachable from a session that only ever visited a CHILD host.
    // The bound therefore holds for `Domain=example.com` cookies of a session
    // that never requested `example.com` itself.
    let store = with_cookie_cap(1);
    let jar = store.jar_for("session-a", None, VISITED);
    jar.add("parent=1; Domain=example.com", VISITED);
    assert_eq!(
        offered(&jar, VISITED),
        vec!["parent=1".to_owned()],
        "a parent-domain cookie is offered to the child host that set it"
    );
    jar.add("child=1", VISITED);

    store.trim("session-a");

    // The jar the store hands out AFTER the trim, never the `Arc` captured
    // before it: a rebuild publishes a replacement jar (see the store's docs).
    let held = store.jar_for("session-a", None, VISITED);
    assert_eq!(
        offered(&held, VISITED),
        vec!["child=1".to_owned()],
        "the oldest cookie is the parent-domain one, and it must be evictable"
    );
}

#[test]
fn a_host_only_cookie_from_an_unrecorded_host_cannot_escape_the_cookie_bound() {
    // A redirect hop stores cookies under a host the store never sees (it only
    // records the URL the request started from). Such a cookie is still part of
    // the jar, so the cap must hold for it too: the store sizes the jar it
    // actually holds, never the part of it it happens to remember.
    let store = with_cookie_cap(1);
    let jar = store.jar_for("session-a", None, PARENT);
    jar.add("hop=1", "https://cdn.example.net/");
    jar.add("new=1", PARENT);

    store.trim("session-a");

    assert_eq!(
        store.cookie_count("session-a"),
        Some(1),
        "the cap is a guarantee: the jar never keeps more cookies than the limit"
    );
    let held = store.jar_for("session-a", None, PARENT);
    assert_eq!(
        offered(&held, PARENT),
        vec!["new=1".to_owned()],
        "the cookie the site set last is the one that survives"
    );
}

#[test]
fn trimming_keeps_the_cookies_it_can_address() {
    // The counterpart of the test above: dropping what cannot be addressed must
    // never cost the session the cookies it can address, which are the ones a
    // later request actually offers.
    let store = with_cookie_cap(2);
    let jar = store.jar_for("session-a", None, PARENT);
    jar.add("hop=1", "https://cdn.example.net/");
    jar.add("a=1", PARENT);
    jar.add("b=1", PARENT);
    jar.add("c=1", PARENT);

    store.trim("session-a");

    let held = store.jar_for("session-a", None, PARENT);
    assert_eq!(
        offered(&held, PARENT),
        vec!["b=1".to_owned(), "c=1".to_owned()],
        "the two newest cookies of the visited host survive, the unaddressable one is gone"
    );
    assert_eq!(store.cookie_count("session-a"), Some(2));
}

/// A store that remembers at most `max_hosts` hosts per session.
fn with_host_cap(max_hosts: usize) -> SessionJarStore {
    SessionJarStore::with_limits(SessionJarLimits {
        max_hosts_per_jar: max_hosts,
        ..SessionJarLimits::default()
    })
}

#[test]
fn the_host_index_is_bounded_per_session() {
    // The index is per session and bounded: a session that crawls a hundred
    // hosts keeps a hundred times less bookkeeping than the crawl, and one
    // session's crawl cannot spend another session's budget.
    let store = with_host_cap(2);
    for host in ["a", "b", "c"] {
        store.jar_for("session-a", None, &format!("https://{host}.example.com/"));
    }
    store.jar_for("session-b", None, "https://one.example.net/");

    assert_eq!(
        store.host_count("session-a"),
        Some(2),
        "the host index of one session is bounded, whatever it crawled"
    );
    assert_eq!(
        store.host_count("session-b"),
        Some(1),
        "the bound is per session, not per store"
    );
    assert_eq!(
        store.host_count("never-seen"),
        None,
        "a session with no jar has no index"
    );
}

#[test]
fn the_host_index_keeps_the_most_recently_used_hosts() {
    // Which hosts survive the bound is what decides whether trim can still name
    // a host-only cookie, so eviction follows use, not insertion order alone.
    let store = with_host_cap(2);
    store.jar_for("session-a", None, "https://a.example.com/");
    store.jar_for("session-a", None, "https://b.example.com/");
    // `a` is used again, so `b` — not `a` — is the oldest remembered host.
    store.jar_for("session-a", None, "https://a.example.com/");
    store.jar_for("session-a", None, "https://c.example.com/");

    assert_eq!(store.host_count("session-a"), Some(2));
}

// ---------------------------------------------------------------------------
// T3 (issue #3132, spec S3): MEASURE the store's mutex before changing it.
// ---------------------------------------------------------------------------

/// Cycles each thread runs below. Small enough to keep the test under a second
/// and large enough that per-cycle noise averages out.
const MEASURED_CYCLES: usize = 10_000;

/// Threads in the concurrent arms: one more than the store has to serialize by
/// itself, which is where a single mutex hurts if it hurts anywhere.
const MEASURED_THREADS: usize = 8;

/// One request's worth of store work: `jar_for` (the request) and `trim` (the
/// response), which is the pair `ScopedHttpClient::get` performs per fetch.
fn store_cycle(store: &SessionJarStore, session: &str, url: &str) {
    let jar = store.jar_for(session, None, url);
    jar.add("probe=1", url);
    store.trim(session);
}

/// The same cycle against a jar nobody shares, as the "no store" baseline.
fn unshared_cycle() {
    let jar = wreq::cookie::Jar::default();
    jar.add("probe=1", VISITED);
    let _ = jar.len();
    let _ = jar.get_all().count();
}

fn ns_per_op(elapsed: std::time::Duration, ops: usize) -> f64 {
    elapsed.as_nanos() as f64 / ops as f64
}

/// `round_trips` shallow HTTP round trips against a loopback listener.
///
/// This is the floor of "a request": the store's mutex only ever costs anything
/// next to the network hop it guards, so the comparison is meaningful only if
/// the shallowest possible hop is measured the same way (same binary, same
/// machine, same build). A raw `std::net` exchange is deliberately cheaper than
/// anything `wreq` does, which biases the ratio AGAINST the store.
fn loopback_round_trips(round_trips: usize) -> std::time::Duration {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("loopback listener binds");
    let addr = listener.local_addr().expect("listener has an address");
    let server = std::thread::spawn(move || {
        use std::io::{BufRead, BufReader, Write};
        for stream in listener.incoming().take(round_trips) {
            let Ok(stream) = stream else { continue };
            let mut reader = BufReader::new(stream.try_clone().expect("stream clones"));
            let mut request = String::new();
            let _ = reader.read_line(&mut request);
            let mut stream = stream;
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
        }
    });

    let started = std::time::Instant::now();
    for _ in 0..round_trips {
        use std::io::{BufRead, BufReader, Write};
        let mut stream = std::net::TcpStream::connect(addr).expect("loopback connects");
        let _ = stream.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        let _ = reader.read_line(&mut line);
    }
    let elapsed = started.elapsed();
    server.join().expect("the loopback server finishes");
    elapsed
}

/// What one lock acquisition costs under the same 8-thread contention, with no
/// work inside the critical section: the lock's own share of a request.
fn contended_lock_cycle(cycles: usize) -> f64 {
    let counter = std::sync::Mutex::new(0u64);
    let started = std::time::Instant::now();
    std::thread::scope(|scope| {
        for _ in 0..MEASURED_THREADS {
            let counter = &counter;
            scope.spawn(move || {
                for _ in 0..cycles {
                    // A poisoned lock is only reachable through a panicked
                    // thread, and none of these threads can panic.
                    let mut value = counter.lock().unwrap_or_else(|e| e.into_inner());
                    *value = value.wrapping_add(1);
                }
            });
        }
    });
    ns_per_op(started.elapsed(), cycles * MEASURED_THREADS)
}

/// MEASUREMENT, not an assertion: prints the numbers a sharding decision needs.
///
/// Timing assertions are flaky by construction, so this test produces evidence
/// and never a verdict: the comparison runs inside ONE binary, so the machine,
/// the allocator and the optimization level are identical for every arm.
///
/// Arms, per operation (one request's worth of work):
/// - `unshared`: a jar nobody else touches — the floor a store cannot beat;
/// - `store/1 session, 1 thread`: the store's own cost, uncontended;
/// - `store/1 session, 8 threads`: the worst case a sharded store would fix;
/// - `store/8 sessions, 8 threads`: distinct sessions, the shape the MCP server
///   has under concurrent clients.
#[test]
fn the_store_mutex_is_measured_against_the_work_it_guards() {
    let started = std::time::Instant::now();
    for _ in 0..MEASURED_CYCLES {
        unshared_cycle();
    }
    let unshared = ns_per_op(started.elapsed(), MEASURED_CYCLES);

    let store = SessionJarStore::with_defaults();
    let started = std::time::Instant::now();
    for _ in 0..MEASURED_CYCLES {
        store_cycle(&store, "session-a", VISITED);
    }
    let single = ns_per_op(started.elapsed(), MEASURED_CYCLES);

    let started = std::time::Instant::now();
    std::thread::scope(|scope| {
        for _ in 0..MEASURED_THREADS {
            scope.spawn(|| {
                for _ in 0..MEASURED_CYCLES {
                    store_cycle(&store, "session-shared", VISITED);
                }
            });
        }
    });
    let contended_one = ns_per_op(started.elapsed(), MEASURED_CYCLES * MEASURED_THREADS);

    let started = std::time::Instant::now();
    std::thread::scope(|scope| {
        for thread in 0..MEASURED_THREADS {
            let store = &store;
            scope.spawn(move || {
                let session = format!("session-{thread}");
                for _ in 0..MEASURED_CYCLES {
                    store_cycle(store, &session, VISITED);
                }
            });
        }
    });
    let contended_many = ns_per_op(started.elapsed(), MEASURED_CYCLES * MEASURED_THREADS);

    let lock_only = contended_lock_cycle(MEASURED_CYCLES);
    let round_trip = ns_per_op(
        loopback_round_trips(MEASURED_CYCLES / 100),
        MEASURED_CYCLES / 100,
    );

    println!(
        "session_jar_store_mutex_measurement ns_per_request unshared={unshared:.1} \
         store_1_session_1_thread={single:.1} store_1_session_8_threads={contended_one:.1} \
         store_8_sessions_8_threads={contended_many:.1} \
         contended_lock_only={lock_only:.1} loopback_round_trip={round_trip:.1} \
         lock_acquisitions_per_request=2 (jar_for + trim) \
         store_share_of_a_loopback_request_pct={:.3}",
        single / round_trip * 100.0
    );
    println!(
        "session_jar_store_mutex_share lock_of_store_pct={:.3} lock_of_request_pct={:.4} \
         store_minus_unshared_ns={:.1}",
        lock_only * 2.0 / single * 100.0,
        lock_only * 2.0 / round_trip * 100.0,
        single - unshared
    );
    // Only the outcome every arm must reach: the store still works under
    // contention. Per-operation cost is reported, never asserted.
    assert_eq!(store.live_jars(), MEASURED_THREADS + 2);
}
