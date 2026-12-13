//! Sizing one session jar: which cookies the bounds drop, and where each lives.
//!
//! Split out of `session_jars.rs` by seam: everything here answers one
//! question — given the cookies a jar holds, which of them must go and at which
//! scope can each one be removed? — and nothing here touches the store's map,
//! its clock or its limits beyond [`SessionJarLimits`].
//!
//! # The parent-domain rule
//!
//! `wreq::cookie::Jar::remove` is scoped by host + path + name: it removes what
//! is stored under an EXACT host key. A cookie's key is its own effective domain
//! when the site sent a `Domain` attribute, and the request host otherwise. So a
//! cookie for `.example.com` that a session collected while visiting
//! `api.example.com` is stored under `example.com` and is reachable through the
//! cookie itself: RFC 6265 domain-match, never string equality between the
//! cookie's domain and a host the session visited.
//!
//! A host-only cookie carries no domain in its snapshot — `Jar::get_all`
//! deliberately keeps snapshots from broadening a scope — so the only thing that
//! can name its key is the session's own host index.
//!
//! # The bound is a guarantee
//!
//! Some cookies cannot be named at all: a redirect hop stores its cookies under
//! a host the store never saw, and a host index that is itself bounded can
//! forget one. Removing what is nameable is therefore not enough on its own, so
//! a trim that must drop anything REBUILDS the jar from the newest cookies
//! that fit, re-adding each at its exact scope. A cookie whose scope cannot
//! be named is dropped by that rebuild: the alternative is a jar that keeps
//! more cookies than the limit, which is the defect this module exists to
//! close.
//!
//! # Identity is the serialisation (#3295)
//!
//! Response cookies are stored by `wreq` into the shared jar outside the
//! store's mutex, so no lock here can serialise an insert against a trim.
//! Narrowing the live jar in place therefore left a window: an insert
//! landing after the snapshot survived the trim and put the tracked jar
//! back over its bound. Always publishing a rebuilt jar closes it by
//! identity instead — an insert raced against the trim lands in the
//! superseded jar, which the store no longer tracks, and the tracked jar
//! is inside its bounds at every publish. The cost is the accepted
//! session-transient loss of cookies an in-flight request sets into a
//! superseded jar; the bound, not the raced cookie, is what survives.
//!
//! # The live jar is never emptied
//!
//! The rebuild therefore builds a NEW jar and hands it back to the store, which
//! publishes it while holding its own mutex. It must never clear the jar it
//! replaces: `wreq::cookie::Jar` locks per operation, so `clear()` followed by
//! `add()` are two separate critical sections, and a request that already holds
//! the shared `Arc<Jar>` can read it EMPTY in between and send it out with no
//! session cookies at all. A rebuilt jar is published already populated, so a
//! reader sees either the jar it holds (whole) or the new one (complete).

use std::sync::Arc;

use wreq::cookie::{Cookie, Jar};

use super::SessionJarLimits;

/// The path a cookie is stored under when its snapshot carries none.
const DEFAULT_COOKIE_PATH: &str = "/";

/// What one trim pass changed, for the store's structured log.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct TrimOutcome {
    /// Oldest cookies the sizing dropped to bring the jar inside its bounds.
    pub(super) removed: usize,
    /// Whether the survivors were republished in a rebuilt jar (#3295:
    /// always, whenever anything was dropped).
    pub(super) rebuilt: bool,
    /// Cookies the rebuild dropped because their storage scope could not be named.
    pub(super) unaddressed: usize,
}

impl TrimOutcome {
    /// Whether the jar was already inside its bounds.
    pub(super) fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// One trim pass, as the store must apply it.
#[derive(Debug, Default)]
pub(super) struct TrimmedJar {
    /// What the pass changed, for the store's structured log.
    pub(super) outcome: TrimOutcome,
    /// The rebuilt jar holding the survivors, re-added at their exact scope.
    /// `Some` whenever the pass dropped anything (#3295: identity is the
    /// serialisation against raced inserts, so even a trim that could name
    /// everything it drops publishes a replacement); `None` only when the
    /// jar was already inside its bounds.
    ///
    /// The store installs this while holding its own mutex, so a request either
    /// keeps the jar it already holds or receives this one already populated.
    pub(super) rebuilt: Option<Arc<Jar>>,
}

/// Bring `jar` back inside `limits`, using `hosts` to name host-only cookies.
///
/// #3295: a trim that must drop anything ALWAYS rebuilds into a new jar; it
/// never narrows the live jar in place. Response cookies are stored by
/// `wreq` into the shared `Arc<Jar>` outside this store's mutex, so an
/// in-flight insert landing after the snapshot would survive an in-place
/// narrowing and leave the tracked jar over its bound. Publishing a rebuilt
/// jar instead makes identity the serialisation: a raced insert lands in
/// the superseded jar the store no longer tracks, and the tracked jar is
/// inside its bounds at every publish.
pub(super) fn trim_to_bounds(jar: &Jar, hosts: &[String], limits: SessionJarLimits) -> TrimmedJar {
    let cookies: Vec<Cookie<'static>> = jar.get_all().collect();
    let drop = how_many_to_drop(&cookies, limits);
    if drop == 0 {
        return TrimmedJar::default();
    }
    let (rebuilt, unaddressed) = rebuild_within_bounds(jar, hosts, limits);
    TrimmedJar {
        outcome: TrimOutcome {
            removed: drop,
            rebuilt: true,
            unaddressed,
        },
        rebuilt: Some(rebuilt),
    }
}

/// Rebuild the newest cookies that fit into a NEW jar, each at its exact scope.
///
/// Returns the replacement jar and how many survivors had to be dropped because
/// their storage scope could not be named. `jar` itself is left untouched: the
/// caller publishes the replacement, so no reader can observe a jar emptied in
/// place (see the module docs).
fn rebuild_within_bounds(
    jar: &Jar,
    hosts: &[String],
    limits: SessionJarLimits,
) -> (Arc<Jar>, usize) {
    let cookies: Vec<Cookie<'static>> = jar.get_all().collect();
    let drop = how_many_to_drop(&cookies, limits);
    let rebuilt = Jar::default();
    let mut unaddressed = 0usize;
    for cookie in cookies.into_iter().skip(drop) {
        // The scope is read from the jar the cookie LIVES in: a host-only
        // snapshot carries no domain, and the replacement holds none of them yet.
        match storage_scope(jar, &cookie, hosts) {
            Some(scope) => rebuilt.add(cookie, scope),
            None => unaddressed += 1,
        }
    }
    (Arc::new(rebuilt), unaddressed)
}

/// The URL that names `cookie`'s exact storage scope, when anything can name it.
///
/// A cookie with a `Domain` attribute names its own key, whatever host the
/// session visited. A host-only cookie names nothing, so the host index is asked
/// which of the hosts it remembers stores a cookie of this name at this path.
/// Two host-only cookies with the same name at the same path on two hosts are
/// indistinguishable here; the first remembered host wins, and removing there is
/// exactly as precise as the snapshot allows.
fn storage_scope(jar: &Jar, cookie: &Cookie<'static>, hosts: &[String]) -> Option<String> {
    let path = cookie.path().unwrap_or(DEFAULT_COOKIE_PATH);
    if let Some(domain) = cookie.domain() {
        return Some(format!("https://{domain}{path}"));
    }
    hosts
        .iter()
        .find(|host| stores(jar, cookie, host, path))
        .map(|host| format!("https://{host}{path}"))
}

/// Whether `host`'s exact host + path scope holds a cookie named like `cookie`.
fn stores(jar: &Jar, cookie: &Cookie<'static>, host: &str, path: &str) -> bool {
    jar.get(cookie.name(), format!("https://{host}{path}"))
        .is_some()
}

/// How many of the OLDEST cookies to drop so both size bounds hold.
///
/// Keeps from the newest backwards: trimming a jar must never discard the cookie
/// a site just set in favor of one it set earlier.
fn how_many_to_drop(cookies: &[Cookie<'static>], limits: SessionJarLimits) -> usize {
    let mut bytes = 0usize;
    let mut drop = cookies.len();
    for (kept, cookie) in cookies.iter().rev().enumerate() {
        let size = cookie.name().len() + cookie.value().len();
        if kept + 1 > limits.max_cookies_per_jar
            || bytes.saturating_add(size) > limits.max_cookie_bytes_per_jar
        {
            break;
        }
        bytes += size;
        drop -= 1;
    }
    drop
}
