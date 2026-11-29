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
//! a trim that still leaves the jar above its bounds REBUILDS the jar from the
//! newest cookies that fit, re-adding each at its exact scope. A cookie whose
//! scope cannot be named is dropped by that rebuild: the alternative is a jar
//! that keeps more cookies than the limit, which is the defect this module
//! exists to close.

use wreq::cookie::{Cookie, Jar};

use super::SessionJarLimits;

/// The path a cookie is stored under when its snapshot carries none.
const DEFAULT_COOKIE_PATH: &str = "/";

/// What one trim pass changed, for the store's structured log.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct TrimOutcome {
    /// Cookies removed one by one, each at its exact storage scope.
    pub(super) removed: usize,
    /// Whether the jar had to be rebuilt because a cookie could not be named.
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

/// Bring `jar` back inside `limits`, using `hosts` to name host-only cookies.
pub(super) fn trim_to_bounds(jar: &Jar, hosts: &[String], limits: SessionJarLimits) -> TrimOutcome {
    let cookies: Vec<Cookie<'static>> = jar.get_all().collect();
    let drop = how_many_to_drop(&cookies, limits);
    if drop == 0 {
        return TrimOutcome::default();
    }
    let mut removed = 0usize;
    for cookie in &cookies[..drop] {
        if remove_at_storage_scope(jar, cookie, hosts) {
            removed += 1;
        }
    }
    if !is_over_bounds(jar, limits) {
        return TrimOutcome {
            removed,
            rebuilt: false,
            unaddressed: 0,
        };
    }
    TrimOutcome {
        removed,
        rebuilt: true,
        unaddressed: rebuild_within_bounds(jar, hosts, limits),
    }
}

/// Whether the jar still holds more than `limits` allows.
fn is_over_bounds(jar: &Jar, limits: SessionJarLimits) -> bool {
    let cookies: Vec<Cookie<'static>> = jar.get_all().collect();
    how_many_to_drop(&cookies, limits) > 0
}

/// Rebuild `jar` from the newest cookies that fit, each at its exact scope.
///
/// Returns how many survivors had to be dropped because their storage scope
/// could not be named.
fn rebuild_within_bounds(jar: &Jar, hosts: &[String], limits: SessionJarLimits) -> usize {
    let cookies: Vec<Cookie<'static>> = jar.get_all().collect();
    let drop = how_many_to_drop(&cookies, limits);
    let mut replaceable: Vec<(Cookie<'static>, String)> = Vec::new();
    let mut unaddressed = 0usize;
    for cookie in cookies.into_iter().skip(drop) {
        match storage_scope(jar, &cookie, hosts) {
            Some(scope) => replaceable.push((cookie, scope)),
            None => unaddressed += 1,
        }
    }
    jar.clear();
    for (cookie, scope) in replaceable {
        jar.add(cookie, scope);
    }
    unaddressed
}

/// Remove `cookie` at the one scope that stores it; `true` when the jar shrank.
fn remove_at_storage_scope(jar: &Jar, cookie: &Cookie<'static>, hosts: &[String]) -> bool {
    let Some(scope) = storage_scope(jar, cookie, hosts) else {
        return false;
    };
    let before = jar.len();
    jar.remove(cookie.clone(), scope);
    jar.len() < before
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
