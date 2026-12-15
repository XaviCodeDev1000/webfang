# cli-english-sweep-comments — Spanish comment/doc-comment sweep (#3641)
Branch: docs/cli-english-sweep-comments · Delivery: single PR (user-ordered), sequential batches committed as work units · Test runner: cargo nextest (webfang_core --all-features lib+tests, webfang_mcp), clippy/rustdoc/fmt on affected crates
Route: inline (one behavior unit; no Writer trigger) · Estimate: 305 comment lines in 53 files to translate/correct

## Specs
S1: "Translate/correct the comments in one PR" — class 1 Spanish prose comments translate to English preserving meaning/identifiers; class 2 English comments falsely claiming current messages are Spanish get corrected to reality; class 3 accurate English mentions where Spanish is the subject (language detection, legacy-prefix handling) stay as documented positive controls.
S2: "Acceptance: re-running the inventory sweep after the change returns zero Spanish-prose comment lines; every remaining hit is class 3 and justified in the PR. cargo fmt --check, clippy on affected crates, and rustdoc (-D warnings) clean; existing test suites green (comments cannot change behavior, doc-comments must still compile)."
S3: "Non-goals: no behavior/string-literal changes, no test-fixture edits (genuine Spanish fixtures in tests stay), no docs/ prose files, no CHANGELOG.md (single-writer policy)."
S4: Inventory command (repeatable, from #3641): python3 glob crates/*/src/**/*.rs; accent regex [áéíóúñ¿¡ÁÉÍÓÚÑ] or claim regex \b(spanish|español)\b on comment lines (//, /*, *). Measured 2026-12-15 on main: files=53 comment-lines=305; top: auth_source.rs 69, keyring_store.rs 50, local_secret_store.rs 25, wizard/identity.rs 19, application/crawler/collector.rs 16, llm/client_tests.rs 16, resource_downloader.rs 10.

## Tasks
T1 (S1,S4) Full hit inventory dumped and classified per line — inline — in progress.
T2 (S1) Translate/correct comments in batches (auth/keyring/secrets, wizard/collector, llm, crawler/ssrf, cli args, remainder) — inline — pending.
T3 (S2) Post-change sweep zero Spanish-prose + fmt/clippy/rustdoc/suites — pending.
T4 (S3) Single PR Closes #3641 (docs/ branch, type:docs) — pending.

## Log
L1 (user, verbatim): vamos a atacar: La masa de comentarios/doc en español en archivos de producción no tocados (domain/auth_source.rs, keyring_store.rs, docs de cli/args, comentarios de evidencia SSRF/WAF…). El repo exige inglés también ahí, pero la #3581 nunca lo incluyó: sería trabajo nuevo con su propia issue si querés atacarlo. - abre una nueva issue bien detallada y la ejecutamos en una unica pr
L2 Issue #3641 created from docs template (labels type:docs, status:approved applied by agent on maintainer's direct instruction in this conversation, area:cli-english-sweep). Inventory command/counts from S4 measured on main f6063b0f1 in the phase4 worktree before branching; re-measured in this tree at T1.
