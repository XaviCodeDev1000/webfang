# BLOQUEO — Lane C, mission C1 (#3129), axis 3 (H6 / the jar-scope file route)

## Question

`--cookie-jar-scope` is a dead flag in the CLI: `CrawlOptions.network.cookie_jar_scope`
has no consumer anywhere in the run path. Should C1 wire the CONSUMPTION — apply the
ranked scope (`flag > config file > default`) to the run's container at the engine's
assembly point — or does the consumption split into its own issue, with C1 shipping
only the parse route (which I reverted, since a config key that parses into a slot
nobody reads is the same accepted-but-unapplied silence this mission closes)?

## Evidence

- `CrawlOptions.network.cookie_jar_scope` (`application/crawl_options/mod.rs`, default
  in the same struct's `Default` impl): **zero consumers** — no reader in
  `application/`, `infrastructure/`, or `cli/orchestrator*`.
- `Container::with_cookie_jar_scope` has exactly two callers, both MCP-side:
  `session_cookies.rs` (`apply_configured_scope`, called from `build_container` by
  BOTH transport binaries at startup) and the MCP session-scope test that drives the
  seam directly. The scope tests (`cookie_jar_scope_test.rs`,
  `cookie_jar_session_test.rs`) never go through the CLI binary; their module docs
  call the scope "server-level", which is why the flag could land in `CrawlOptions`
  and stay inert.
- The natural consumption point is the engine's container assembly
  (`application/crawler/`) — **Lane B's row** per `README-4-lanes.md` — and wiring it
  is a behavior change: today every CLI run serves from a `shared` jar no matter what
  the flag says.

## Options seen (owner decides)

1. **C1 wires the consumption now** (owner authorizes crossing into Lane B's
   assembly point): the ranked scope applies to the run's container; the flag and the
   config file both become live in one slice. Cost: a crawl-path behavior change
   (session/operation jars become real for CLI runs), one lane boundary crossed with
   explicit authorization, plus the e2e pins for the newly-live behavior.
2. **Split**: C1 ships the parse route + the MCP event pin (already committed); the
   consumption becomes its own issue (T2a-2 completion), wiring BOTH the flag and the
   config-file route in one slice. Cost: H6 stays half-open until then — the file
   route lands with the consumption slice; no crawl-path behavior change inside this
   PR.

## What I did instead

The staging I had written (FieldBook slot, config stage at ConfigFile rank, env/cli
stage at Cli rank via `ArgSources`, projection + the contested-field merge) is
REVERTED — a route into a slot nobody reads is accepted-but-unapplied, the exact
silence the mission exists to close. What shipped from axis 3: the MCP event pin
(decision 4, `crates/webfang_mcp/tests/mcp_cookie_jar_scope_event_test.rs`) — the
rejection event is pinned at WARN with the offending value and the fallback named,
plus the negative control. Axis 1 and axis 2 are committed (`e6dbc58b`, `dd044252`)
with all gates green.

## Resolution (owner, 2026-11-29)

Option 2, **split**. Axis 3 ships only the MCP event pin (`b084a365`); the consumption — and the
`cookie_jar_scope` file route with it — becomes **#3161** (`fix(cli)!: --cookie-jar-scope is
inert`), where `application/crawler/` is in scope from the start and the file route lands beside
its reader. Recorded on #3129 as a comment. This blockage is closed; nothing else in C1 depends on
it.
