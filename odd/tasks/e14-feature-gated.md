# T10 E14 — name the feature a tool needs instead of failing opaquely

Branch `fix/e14-feature-gated` · worktree `~/Projects/Rust/webfang-worktrees/fix-e14-feature-gated`
· base `origin/main @ 8582338b`. Issue #3296.

Branch state, measured 2026-12-04: **zero commits** on top of `origin/main`. Nothing is written.

## Specs

S1 — Verbatim from #3296: "`crates/webfang_mcp` has no `FeatureGated` error — `git grep FeatureGated
origin/main -- crates/webfang_mcp/` returns nothing — so a tool that needs a feature the binary was
built without fails in a way that does not name the feature or the tool."

S2 — Verbatim: "A tool whose feature is compiled out answers a structured error naming **the tool**
and **the feature**, distinguishable from 'the tool does not exist' and from a runtime failure."

S3 — Verbatim: "The error is produced on a binary built without the feature, asserted by a test that
would fail" (asserted by a test that fails if the error were opaque).

S4 — `FeatureGated` already exists in the core: `crates/webfang_core/src/domain/error/domain_error.rs`
(carries 38 hits at `8582338b`, including `domain/downloader_port.rs`). Reuse that shape; do not
invent a second vocabulary for the same condition.

## Tasks

- T1 · S1,S4 · writer · the MCP-side error: names the tool and the feature, and is distinguishishable
  from "unknown tool" by a machine-readable code, not by prose
- T2 · S2 · writer · emit it from the dispatch path when the feature is compiled out
- T3 · S2,S3 · writer · a test that fails against an opaque error, plus the crate gates

## Constraints

- The tool count is pinned by `crates/webfang_mcp/tests/stdio_handshake.rs`: adding an error must not
  add, remove or rename a tool.
- Canonical location is `crates/webfang_mcp/src/mcp_server/`; never create code in that crate's root
  `src/`.
- Every tool result is neutralized and provenance-wrapped (Layer 1, `mcp_server/provenance.rs`). An
  error is a result too: it must travel the same path.
- Do not touch `.github/`, `docs/` or `CHANGELOG.md`. No production `.unwrap()`.

## Log

**L1** — Owner instruction, 2026-12-04, translated to English (the original lives in the session
transcript): "Let's finish everything that is pending; remember to delegate ODD, reviews and official
documentation."

**L2** — Why the item was orphaned (recorded in #3296): #3098 (T14) declared E14 out of scope —
"separate slice, T10" — and T10's issue (#3179) only covered the SSRF deny-set ranges, so the item
passed from one slice to the next and nobody received it.

**L3** — Measured 2026-12-04 on `8582338b`: `codedb <root> word FeatureGated` → 38 hits, all in
`webfang_core`; `git grep -n 'method_not_found\|MethodNotFound' -- crates/webfang_mcp/src` → no
matches, so the MCP crate does not even have a named "unknown tool" error to differentiate from.
