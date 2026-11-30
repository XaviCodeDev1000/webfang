# T10 (Lane A half) — forbidden-range deltas in `is_forbidden_ip` (#3179)

Mission of Lane A. Issue #3179 (`status:approved`). Branch `feat/t10-obscura-deny-set` @ `9d473239`. The other half of T10 (browser-backend E2E, preflight failing with `OBSCURA_ALLOW_PRIVATE_NETWORK` on, version pin 0.2.5) belongs to Lane B.

## Specs

**S1** (owner, verbatim): "Alcance tuyo: los DELTAS DE RANGO en `domain/ssrf_guard/classification.rs::is_forbidden_ip`, que hoy le faltan: multicast IPv4 224.0.0.0/4 (hoy solo esta en el always-denied), TEST-NETs 192.0.2.0/24 198.51.100.0/24 203.0.113.0/24, benchmark 198.18.0.0/15, site-local fec0::/10 y 100::/64."

**S2** (owner): "Son contenido faltante de la FUENTE UNICA, no una lista paralela." They are added to `is_forbidden_ip`'s own path (directly or through a helper it already owns), never as a second list consulted somewhere else.

**S3** (owner): "agregar rangos hace fallar targets que antes pasaban, asi que es cambio de contrato observable y lleva `!` en el titulo." The PR title carries `!`.

**S4** (owner): "NO toques `infrastructure/downloader/obscura*` ni `cli/preflight.rs` sin avisarme." Those are Lane B's half; a file outside the surfaces below is read-only and the mission stops.

**S5**: RED first, per rule. For each added range, a target that `is_forbidden_ip` accepted BEFORE must be rejected AFTER; observe and paste the RED before writing the fix.

**S6**: the existing negatives must keep working — `8.8.8.8`, `1.1.1.1` and other globally routable literals stay allowed, and `is_forbidden_ip_with(ip, true)` keeps opening exactly `127.0.0.1` / `::1` and nothing else.

## Measured baseline (verified, do not re-derive)

- `is_reserved_v4` accepts only `240.0.0.0/4` minus broadcast (`octets()[0] & 0xF0 == 0xF0`), so `224.0.0.0/4` is NOT covered by it.
- `is_ipv6_unique_local` is `segments()[0] & 0xfe00 == 0xfc00` (fc00::/7), which does NOT contain `fec0::/10`.
- Nothing in `is_forbidden_ip` covers the three TEST-NETs, `198.18.0.0/15` (RFC 2544) or `100::/64` (RFC 6666 discard-only).
- `is_always_denied_ip` (classification.rs:159) already carries multicast; that set is the never-allowable set (FIN-017), a different contract — the delta here is the general guard.

## Tasks

- T1 · S1,S5 · RED: a test per range proving the CURRENT code accepts (i.e. does not deny) a literal from each of the six deltas · commit RED
- T2 · S1,S2,S6 · GREEN: the ranges enter `is_forbidden_ip`'s single source, with the RFC comment style of its neighbours · commit GREEN
- T3 · S1-S6 · gates + PR with `!` in the title, `!` NOT in the commit subjects · commit

## Log

- L1 — Owner assignment (verbatim): "T10 te corresponde a vos la mitad de superficie: #3179 (recien abierto, status:approved)". Scope, single-source rule, the `!`, and the Lane B exclusion are quoted in S1-S4.
- L2 — Worktree: the pre-existing `feat-t10-obscura-deny-set` (clean, `9d473239`, `reason=own-registered-target`, identity manifest present). A new worktree could not be bootstrapped: the safety guard blocks both reading and writing that tree's environment file. Owner chose reusing this tree (option A) knowing Lane B shares the nominal surface; this mission stays inside the S1 surface.
- L3 — `codedb "$PWD" reindex` → rc 0, 2305 files, `head 9d473239` matches, so the intelligence tools resolve to this tree and not to main.
