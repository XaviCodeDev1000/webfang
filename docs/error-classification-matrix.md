# Error Classification Matrix

**Status:** Closed contract (2026-08-21). Every cell below is a final, human-approved decision.
**Amendment 2026-11-18:** language rule unified to English only (owner decision, tracked in
`odd/tasks/english-only-messages.md`). The "Spanish message" / "Spanish text" wording in the
MCP projection table is removed. No exit code, error class or mapping changed.
**Amendment 2026-11-26 (T14):** `CliExit` gained `SsrfBlocked` (70) and `WafBlocked` (71), so an
endpoint the SSRF guard refuses is no longer remapped into the transient 69, and an all-WAF run
has its own code. The MCP contract additions (panic envelope, `validate_url` params, derived tool
count) are appended at the end; no other row changed.
**Contract ID:** `261bdb66-197e-420f-a73b-66c0e889102d`
**Source roadmap:** Stabilization Sprint 1-2 — Error classification (P0-err), Gate 1.

This matrix is the single source of truth for operational error semantics in WebFang.
Any new error variant MUST be classified here and in code in the same change; the
compiler enforces this (see [Exhaustiveness enforcement](#exhaustiveness-enforcement)).

## Taxonomy

`ErrorClass` lives in the domain layer (`domain/error/`) — classification is decided
where the error is born and derived upward through existing `From` conversions.

| Class | Meaning | Retry policy (wired in Sprint 7-8) |
|---|---|---|
| `TransientRetriable` | Expected transient failure; safe to retry immediately (bounded). | Yes, immediate |
| `TransientBackoff` | Transient but requires waiting (rate limits, timeouts, pools). | Yes, after backoff |
| `PermanentFatal` | Retrying cannot succeed (bad input, 4xx, WAF, TLS). | Never |
| `InternalFatal` | Invariant violation / bug indicator / data-integrity risk. | Never; abort batch |
| `DomainRecoverable` | Single-item domain failure; job continues without that item. | N/A (skip item) |

## Default exit codes by class (CLI boundary only)

Exit-code knowledge stays OUT of the domain. The mapping lives in `cli/error.rs`.

The numeric codes themselves are defined once, as the `EXIT_*` constants in
`crates/webfang_core/src/cli/error.rs`; this document is the contract those
constants and helpers are pinned against
(`matrix_doc_agrees_with_the_class_exit_helpers` for the class defaults,
`matrix_doc_exit_codes_are_exit_constants` for every family/override row,
`test_exit_code_constants_values` for the literals). If a row and a constant
disagree the tests fail and the document is fixed in the same change — there
is no second authoritative copy of the numbers.

| Class | Default exit |
|---|---|
| `TransientRetriable` / `TransientBackoff` | 69 (EX_UNAVAILABLE) |
| `PermanentFatal` | varies by variant (see overrides) |
| `InternalFatal` | 3 (`ScraperFailure`) |
| `DomainRecoverable` | 0 if any item succeeded; 65 if ALL items failed |

## Matrix

### Family 1 — Network / HTTP / Timeout

| # | Error | Class | Exit | Retry |
|---|---|---|---|---|
| 1 | Connection reset / temporal DNS failure | TransientRetriable | 69 | Yes, immediate |
| 2 | HTTP 5xx | TransientRetriable | 69 | Yes, exponential backoff |
| 3 | RateLimited (429) | TransientBackoff | 69 | Yes, honors Retry-After |
| 4 | Timeout / GlobalTimeout / SlowlorisTimeout | TransientBackoff | 69 | Yes, after wait |
| 5 | HTTP 4xx (except 429) | PermanentFatal | 64/65 per variant | No |
| 6 | DNS failure / TLS failure | PermanentFatal | 69 / 76 | No |
| 7 | WafChallenge / WafBlocked | PermanentFatal | 71 when EVERY failure is WAF; 77 for the robots.txt rule | No |
| 8 | Generic indeterminate Network error | TransientRetriable | 69 | Yes, bounded |
| 8a | `RobotsUnreachable` (robots.txt unreadable: 5xx, network, body read) | TransientBackoff | 69 | Yes, behind a restartable window |

Rationale for #8: indeterminate network errors are overwhelmingly transient in
practice. Classifying them `InternalFatal` would abort entire runs on routine
network hiccups — and would make crash-matrix resume testing (Sprint 3-5)
impossible.

Rationale for #8a: a robots.txt that cannot be READ has not DENIED anything,
and it is not a WAF block either (#3137, landed in #3156). The verdict is a
defer — `RobotsDecision::Unreachable { retry_in }`, RFC 9309 §2.3.1.4 — and
`ScraperError::RobotsUnreachable` classifies `TransientBackoff`, so it takes the
class default 69 without inverting a single existing row. `RulesDenied` is
never reused for an unreachable origin, which is what used to mislabel a dead
origin as `WafBlocked(url, "robots.txt")`. The split by failure mode is the
protocol's: a definitive 4xx is `NoRobots` (allowed, §2.3.1.3); a 429 stays
transient, never "no robots". The cell is keyed by ORIGIN (scheme+host+port),
re-probes after a five-minute TTL, and on the crawl side the unvetted link is
not queued and the defer is counted in `robots_unreachable`, apart from the
error total, because a robots outage defers pages, it does not fail them.

Row 8a is sub-numbered rather than inserted as "9": rows 9-34 are cited by
number from code, tests and this document, and no anchor here authorizes
renumbering them.

### Family 2 — Limits / Budgets

| # | Error | Class | Exit | Retry |
|---|---|---|---|---|
| 9 | MaxDepthExceeded / MaxPagesExceeded / CrawlLimit | DomainRecoverable | 0/2 | No |
| 10 | UrlExcluded | DomainRecoverable | — | No |
| 11 | ResourceExhausted{SitemapUrls,SitemapDepth} / SitemapDepthExceeded | DomainRecoverable | 2 | No |
| 12 | ResourceExhausted{RamBudget} | TransientBackoff | 69 | Yes |
| 13 | SemaphoreInanition | InternalFatal | 3 | No |
| 14 | PayloadTooLarge | PermanentFatal | 65 | No |

Rationale: budget exhaustion by design (#9-11) is the crawler doing its job, not a
failure. RamBudget backpressure (#12) resolves itself when memory frees.
SemaphoreInanition (#13) indicates a backpressure configuration bug.

### Family 3 — Domain / Content

| # | Error | Class | Exit | Retry |
|---|---|---|---|---|
| 15 | InvalidUrl / UrlParse / Validation | PermanentFatal | 64 | No |
| 16 | Parse (HTML) / Readability / Conversion / Extraction | DomainRecoverable | 65* | No |
| 17 | ExtractionFailed | DomainRecoverable | **65 override** | No |
| 18 | InvalidContentType | DomainRecoverable | — | No |
| 19 | SpaDetected | PermanentFatal | 76 | No |
| 20 | SitemapEmpty / SitemapNotFound | DomainRecoverable | **2 override** | No |

\* Per-item failures surface as exit 65 only when ALL items failed.

### Family 4 — Persistence / Internal infrastructure / AI

| # | Error | Class | Exit | Retry |
|---|---|---|---|---|
| 21 | Io transient (`Interrupted`, `WouldBlock`, `TimedOut`) | TransientRetriable | 74* | Yes |
| 22 | Io permanent (`NotFound`, `PermissionDenied`, rest) | PermanentFatal | **74 override** | No |
| 23 | Persistence / Storage / Checkpoint / Serialization | InternalFatal | 3 | No |
| 24 | SessionPool | TransientBackoff | 69 | Yes |
| 25 | Middleware | TransientBackoff | 69 | Yes |
| 26 | Ingestion (Elastic) | TransientBackoff | 69 | Yes |
| 27 | Config / ConfigFile / H2Config | PermanentFatal | **78 override** | No |
| 28 | FeatureGated | PermanentFatal | 64 | No |
| 29 | AI: ModelLoad / Inference / InvalidThreshold | InternalFatal | 3 | No |
| 30 | AI: ChunkTooLarge / Tokenize / Download / CacheValidation / OfflineMode | DomainRecoverable | 78*/69* | No |
| 31 | CrawlSession: InvalidConfiguration / CheckpointUnwritable (P6-2) | PermanentFatal | **78 override** | No |
| 32 | CrawlSession: Internal (P6-2) | InternalFatal | 3 | No |
| 33 | CrawlError: InvalidSession (P6-2 slice 2) | PermanentFatal | **78 override** | No |
| 34 | CrawlError: PartialRun (run ended early carrying partial results, #2338) | InternalFatal | 3 | No |

Rows 21-22 classify by `io::ErrorKind`, mirroring the existing
`DownloadError::classify()` behavior. Rows 29-30 document the existing
`SemanticError::classify()` decisions verbatim — no semantic change.

Row 23 is the heart of Gate 2: data-integrity errors are NEVER blindly retried.

Row 26 is materialized end-to-end as of #1949: BOTH call sites — the
batch pipeline (`cli/batch_flow.rs::run_batch_elastic`) and the single-run
orchestrator (`cli/orchestrator.rs`) — route every ingestion failure through
`cli::error::ingestion_exit_for` (classify → typed overrides → class
default), so the transient backend failure exits 69 as declared. The
sub-case split is deliberate and pinned:

- **Backend-transient** — a network-class re-download failure or an
  ingestion timeout → `TransientRetriable` / `TransientBackoff` → 69,
  "retry yes". This is the cell the row declares.
- **Panicked or cancelled ingestion task** — constructed as
  `ScraperError::Ingestion` by `cli/elastic.rs::join_failure` — classifies
  `InternalFatal` → exit 3: a data-loss defect is never a retryable
  outage. A closed CPU bridge and a repository persistence failure share
  this arm (row 23 semantics).

Pins: the `ingestion_*` routing tests in `cli/error.rs` and the behavioral
`batch_transient_ingestion_failure_exits_unavailable`
(`tests/batch_export_exit_code_test.rs`, `persistence`-gated like the
`--elastic` sink it drives).

### Special cell — `Cancelled`

`Cancelled` is a cooperative control signal (shutdown token), NOT an operational
failure. Treatment:

1. **Primary path:** intercepted at the CLI boundary BEFORE classification →
   graceful shutdown, and the exit code then reports the OPERATOR SIGNAL that
   stopped the run (D3, #3162; landed in #3176): SIGINT → 130, SIGTERM → 143,
   SIGHUP → 0 (no distinct code). Exit 0 therefore no longer answers "the run
   was cancelled"; it answers "SIGHUP stopped it". The signal says how the run
   ended, never that it succeeded.
2. **Defensive fallback:** if it ever escapes through an unexpected path,
   `classify() -> InternalFatal` so it can never be retried or silently swallowed
   while the runtime is tearing down.

### Special cell — `PartialRun`

A run that ended early (stall, unrecovered pause) is still a FAILED run (#2313);
carrying partial results (#2338) does not soften the class. Treatment:

1. **Primary path:** the CLI intercepts the typed variant BEFORE conversion,
   writes the partial results with the normal export path, and exits with the
   failure code (69) after the report — the operator sees both the partial
   output and the failure.
2. **Conversion fallback:** `From<CrawlError>` maps the rendered message
   through `ScraperError::Internal` — the exact error the same failure
   produced before the variant existed. Programmatic consumers (batch, MCP)
   should match the typed variant to reach the partial results.

## Typed overrides over class defaults

| Condition | Exit | Reason |
|---|---|---|
| All URLs blocked by robots.txt rules / WAF | 77 | Caller lacks permission, not a service fault. An UNREACHABLE robots.txt never lands here: it is a defer (row 8a, exit 69), not a denial (#3156) |
| Every failure is `ScraperError::WafBlocked` (all-WAF run) | 71 | The origin answered and refused; there is no outage to retry (T14, `waf_blocked_exit_when_all_failures_are_waf`) |
| `connect` / `doctor` endpoint refused by the SSRF guard | 70 | Pre-socket policy refusal, not a network fault; no longer remapped into 69 (T14, `CliExit::SsrfBlocked`) |
| ExtractionFailed (typed `matches!`) | 65 | Content-quality failure, not network |
| Sitemap empty / empty discovery | 2 | Technical success, null result |
| `--dry-run` whose seed the SSRF entry guard refuses | 2 | Policy refusal, not an empty site (#1381) — the refusal is pre-socket, so discovery still returns `Ok` with zero URLs |
| Config errors | 78 | EX_CONFIG |
| Io permanent | 74 | EX_IOERR |
| InternalFatal | 3 | Job failure — NOT user usage error |

### Boundary status

As of PR #840, the Io → 74 override (rows 21/22) is materialized end-to-end:
`ScraperError::classify` splits `Io` by `io::ErrorKind` (mirroring
`CrawlError::classify`), and both all-failed precedence chains in
`cli/orchestrator.rs` (`report_phase` and `batch_exit_code`) route
permanent-kind I/O failures through `permanent_io_error_exit_for` to
`CliExit::IoError` (74), placed after the InternalFatal sweep and before the
ExtractionFailed check.

Remaining divergences between `ScraperError::classify` and this matrix
(ExtractionFailed, Conversion, Readability/Extraction, Middleware) are
still open; reconciliation is deferred to a separate audit — #839 is closed
and tracks nothing. The Ingestion divergence, #839's fifth member, is
resolved for exit-code purposes by #1949: the batch call site routes
ingestion failures through `cli::error::ingestion_exit_for`, so the
transient backend failure honors row 26 (69) while the `Ingestion`
variant's `InternalFatal` classification (panicked/cancelled tasks) is the
pinned sub-case split documented under the Family 4 table. The single-run
call site (`cli/orchestrator.rs`) routes through the same helper as of
#1949, closing the last pre-fix mapping.

As of #957, the Family 2 budget rows are materialized end-to-end too:
`ScraperError::CrawlLimit` classifies `DomainRecoverable` (rows 9 and 11) and
`ScraperError::ResourceExhausted` is a typed 1:1 pass-through of
`CrawlError::ResourceExhausted` that preserves the kind split (row 11 →
`DomainRecoverable`, row 12 → `TransientBackoff`). Previously both flattened to
variants classifying `PermanentFatal`/`InternalFatal`, inverting the class for
every consumer of `ErrorClass` at the `ScraperError` layer.

## Exhaustiveness enforcement

1. `CrawlError::classify()`: flat match, zero wildcard arms. Adding a variant
   without classification fails compilation (E0004).
2. `#[non_exhaustive]` removed from `CrawlError`: workspace-internal crate; the
   attribute only forced wildcards and hid misalignments.
3. `CrawlErrorCategory`: `_ =>` catch-all removed; every variant mapped explicitly.
4. DoD test: each `ErrorClass` maps to its documented default exit code.

    ## Explicit non-goals (this sprint)
    
    - **No retry-loop wiring.** `RetryPolicy` keeps its current behavior until the
      Sprint 7-8 budget model exists (thundering-herd protection). The matrix makes
      the data available; consumption is deferred by design.
    - No changes to `HttpError` / `DownloadError` classifications (already explicit
      and correct); they are documented here as upstream inputs.
    
    ## Boundary status of the class → exit helpers (F-10, #1294)
    
    `default_exit_code_for_class` and `cli_exit_for_class` are the canonical code form of
    the table above. Their production call-site count is **zero**: exit codes are still
    decided where each error is turned into a `CliExit`, across ~138 explicit
    constructions. That is a documented state, not a pending refactor — the one site that
    consumes `classify()` today (`cli/export_flow.rs`) uses it for control flow
    (abort vs. fall back vs. count), not to pick an exit code, so routing it through the
    helper would be wrong.
    
    Two invariants keep this honest without a mass migration:
    
    1. `matrix_doc_agrees_with_the_class_exit_helpers` (`src/cli/error.rs`) parses the
       "Default exit codes by class" rows and compares them against the helper, including
       the two classes that must stay unpinned. The document cannot drift from the code.
    2. `matrix_doc_exit_codes_are_exit_constants` (`src/cli/error.rs`) parses every
       exit number in the Family tables and the Typed-overrides table and checks
       each against the `EXIT_*` constants in `cli/error.rs`, and each constant
       against the document — a code invented in prose or dropped from the
       prose fails (#3436).
    3. The existing DoD tests pin the helper's own values.
    
    If the taxonomy is ever adopted, do it row by row with an exit-code test per site, not
    by rewriting the mapping call-sites in one pass.
    
    ## How a class reaches an MCP client instead of an exit code (P6-5, #1294)
    
    MCP has no exit channel, so "CLI says 69, MCP says…" is the wrong question: the two
    surfaces are projections of one classification, not two competing ones.
    
    | Situation | CLI | MCP |
    | :--- | :--- | :--- |
    | Unroutable request (bad params, unknown tool, forbidden target) | exit 64 usage / 69 unavailable, message on stderr | JSON-RPC error: `-32602` invalid params, `-32601` method not found |
    | The tool ran and failed (network, WAF, robots, budget, empty result) | per-class exit above | `result.isError: true` + text — deliberately **not** a protocol error, so the caller actually sees the message |
    | Request shape the transport rejects (bad `Accept`, bad `Content-Type`, non-2.0 body, no session) | n/a | HTTP 406/415/422 from rmcp, before JSON-RPC exists |
    | Server cannot serve at all (container construction) | exit 78 config | process refuses to start; typed stderr + exit code (#1123) |
    
    The last two rows are the boundary #1294 documents rather than closes: they are owned
    by the framework and by the supervisor, not by the error mapping. Rule of thumb, from
    rmcp's own contract: `Err(McpError)` means "your request was unroutable", `Ok(CallToolResult::error(..))`
    means "the job failed, here is why" — and an agent only reads the second one.
    
    See `docs/ssrf-layers.md` for the `-32602` SSRF row and `crates/webfang_mcp/tests/mcp_transport_contract_test.rs`
    for the framework rows.

    ## MCP contract pinned by T14

    Four behaviors are contract, not implementation detail:

    1. **One panic envelope on both transports.** A contained panic answers JSON-RPC `-32603`
       carrying `PANIC_CONTAINED_MESSAGE` inside a `CallToolResult` error. HTTP and stdio share the
       constant; a transport that answered a success-shaped result would hide the failure from the
       agent. The panic probe itself requires a development build AND its env switch, so a release
       binary never advertises it.
    2. **`validate_url` refuses unusable targets as invalid params.** `valid: false` answers
       `-32602` and keeps `valid` / `reason` / `reason_code` in the error `data`; it is never a
       success result with a failure body.
    3. **The tool count is derived.** `MCP_TOOL_COUNT` comes from `McpHandler::mcp_tool_count()`
       (`list_all()`), and the pin literal lives in
       `crates/webfang_mcp/tests/common/mcp_contract.rs` (`PINNED_TOOL_COUNT`);
       `crates/webfang_mcp/tests/stdio_handshake.rs` only verifies it over the wire — there is
       no second hardcoded number to drift.
    4. **Panic containment preserves the cause where the surface allows it.** `handle_completions`
       keeps the original error chain instead of flattening it to its rendering.
