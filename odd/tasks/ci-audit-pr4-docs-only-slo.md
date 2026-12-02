# PR 4 — make the docs-only SLO reachable

Slice 4 of the five-PR CI/CD audit remediation. Issue: #3154 (approved). Parent: #3149. Depends on #3153 (merged).
Branch `ci/docs-only-slo`, base `main` @ `e279c15d`, worktree `~/Projects/Rust/webfang-worktrees/ci-docs-only-slo`.

## Specs

S1. "Fold `ci.yml:toolchain` into `change-scope`."

S2. "Scope `doc-quality` on the change plan."

S3. "Gate `mutants-pr-prepare` on a diff filter."

S4. "Give `repo-guards` the cache from #3153 plus a tool-binary cache, and take the mutation harness
off the per-PR path."

S5. "Delete `ci.yml:release` (`:2322-2392`): `webfang-linux-x86_64` has zero consumers, and it
duplicates real work `release.yml` does."

S6. "`docs.yml`: drop `rustdoc-markdown` from `validate` (compiled, never invoked), checksum the
`mdbook-linkcheck` download (the repo already does this for shellcheck/zizmor/obscura), fix the
paths filter (`docs/book.toml`, not a root `book.toml`; add `.github/workflows/docs.yml`,
`scripts/build-llm-artifact.sh`, `mise.toml`)."

S7 (the commitment being made reachable, verbatim from `docs/ci-slo.md:18`).
`| Docs-only | 3 min | Docs-only changes: cheap validation, no cargo |`

S8 (proof gate). "Wall time of a docs-only PR before and after, against the `docs/ci-slo.md:18` line. Declarative
"smoother" is not evidence."

## Problem (verbatim from the issue)

"`repo-guards` (`ci.yml:224`) is a `gate.needs` producer with **no** `rust-cache`: it builds
`tools/intra-crate-lint` cold (`:255`), runs `cargo fetch --locked` over the whole graph (`:389`)
and runs `scripts/test_guard_coverage.sh` **with mutations** (`:1204`, `:1212`)."

"`doc-quality` (`ci.yml:1932`) has no scope `if:` and runs `cargo doc` + `cargo test --doc`."

"`mutants-pr-prepare` (`mutants.yml:115`) runs on every PR and `merge_group` with `fetch-depth: 0`
and `cargo-mutants@27.1.0` installed, to discover an empty mutant set."

"`ci.yml:toolchain` occupies a whole runner to read two strings, and blocks `fmt`, `clippy`,
`test-core`, `security`, `obscura-hybrid` while four other jobs already skip it."

## Tasks

| ID | Task | Spec | Route | Commit |
|---|---|---|---|---|
| T1 | Fold `toolchain` into `change-scope`; update `gate.needs` and the structure test | S1 | inline | `ci: fold the toolchain probe into the change plan` |
| T2 | Scope `doc-quality` on the change plan | S2 | inline | `ci: skip doc-quality when the diff cannot affect docs` |
| T3 | Gate `mutants-pr-prepare` on a diff filter | S3 | inline | `ci: stop discovering an empty mutant set on every PR` |
| T4 | `repo-guards`: adopt the composite with cache + tool-binary cache; move the mutation harness off the per-PR path | S4 | inline | `ci: cache repo-guards and stop mutating the guard harness on PRs` |
| T5 | Delete `ci.yml:release`; update `gate.needs`, the structure test and the coverage tsv | S5 | inline | `ci: delete the unused webfang-linux-x86_64 build job` |
| T6 | `docs.yml`: drop `rustdoc-markdown`, checksum the linkcheck download, fix the paths filter | S6 | inline | `ci(docs): drop a phantom step, verify the download, fix the filter` |
| T7 | Measure a docs-only PR before and after against `docs/ci-slo.md:18`, and record both numbers | S8 | inline | `docs(slo): record the measured docs-only wall time` |

## Measured anchors (base `e279c15d`; the issue's line numbers predate #3187)

- `ci.yml:118` `toolchain:` job · `:174` `change-scope:` · `:224` `repo-guards:`
- `ci.yml:395` `cargo fetch --locked` · `:1266` `scripts/test_guard_coverage.sh` · `:1274` `scripts/tests/test_guard_coverage.sh`
- `ci.yml:2007` `doc-quality:` · `:2404` `release:` (the issue says `:2322-2392`, stale)
- `ci.yml:2131` the `gate:` job's `needs:` list, 15 jobs
- `mutants.yml:115` `mutants-pr-prepare:` · `:127` `fetch-depth: 0` · `:183` the shard job's `outputs.shard_count != '0'` guard
- `docs.yml:19-22` the `paths:` filter naming a root `book.toml` · `:61` the linkcheck download · `:5` the `rustdoc-markdown` mention

## Log

L1 (user, verbatim): "Listo. Como el worktree no existía y elegiste crearlo: 1. git worktree add -b ci/docs-only-slo .../ci-docs-only-slo main → rama ci/docs-only-slo desde main (HEAD b68e67f3). 2. Escribí .envrc con las 5 líneas exactas. 3. Corrí direnv allow. Verificado: proxy de identidad OK (ci-docs-only-slo ↔ ci/docs-only-slo), .envrc con 5 líneas, ignorado por .gitignore, los cuatro valores exportan bien y git status queda limpio. Sigue pendiente, ahora sí en un worktree recién creado, el resto del bootstrap que ya te mentioned antes: copiar .env desde main, escribir el manifiesto de identidad con scripts/worktree_identity.sh y indexar con codegraph init + codedb reindex. No lo hice porque no estaba en lo que pediste; decime si lo completo."

L2 (correction): the worktree was created from `b68e67f3` — the local `main` of the checkout the human ran it from was four commits behind. Fast-forwarded to `origin/main`: `2ea2ef3d`, then `e279c15d` after #3187 merged. No local commits were rewritten (the branch had none).

L3 (evidence): #3187 merged as `e279c15d`, so `.github/actions/setup-rust-env/action.yml` and `.github/dependabot.yml` are on the base — the S5 invariant can be honoured instead of adding a fifth copy of the prologue.

L4 (bootstrap): `.env` deliberately not copied — this slice touches workflow YAML only, and the host refuses agent access to that file. Identity manifest written; `codegraph init` + `codedb reindex` → 2310 files, `root` = the worktree, `head` = `2ea2ef3d`.

L5 (T1 premise, corrected): folding `toolchain` into `change-scope` is NOT contained in
`ci.yml` + the structure test. `scripts/test_ci_gate_structure.sh` derives the expected
`gate.needs` from `FULL_PRODUCERS`/`NARROW_PRODUCERS` in
`crates/webfang_benchmark/src/bin/ci_plan.rs` (assertion 1) and from the declared job ids
(assertion 2), and `scripts/test_ci_plan.sh:124` pins the narrow `required_producers`
string exactly. Proven on a scratch copy of `ci.yml` with the deletion applied and the
planner untouched — the required check failed twice: `FAIL: gate.needs drifted from the
planner: extra=[] missing=[toolchain]` and `FAIL: planner names jobs that do not exist in
ci.yml: toolchain` (16 assertions passed, harness rc=1); with a patched planner copy the
same harness ran 28 assertions + 10 self-tests, rc=0. Tracked as an
`interaction_required` stop rather than a guess, and the surface expansion was approved
(planner + `test_ci_plan.sh`). Also established for the T1 edit: `/tmp`-scratch proof of
the structure test's `job-not-found` rejection of a retired allowlist entry, which is why
`release` had to leave the advisory table in T5.

L6 (T5/T6 done): `ci.yml:release` (`:2404-2440` on `e279c15d`) deleted — the
`webfang-linux-x86_64` artifact has no consumer in the repo (the only other hits are the
frozen `evidence/` records and an unrelated tar-entry name in
`scripts/test_archive_reproducibility.sh`) and `release.yml` builds the real artifacts.
Repaired: the flow-header line, the `release 604` cache-budget weight, the `notify`
comment (it also claimed `coverage` never runs on schedule, which its own `if:` list
contradicts), the `mcp` comment citing "the existing release chain", and the `release`
advisory exemption in the structure test (a retired entry now fails 3b as
`release(job-not-found)`). `docs.yml`: `validate` no longer installs `rustdoc-markdown`
(compiled, never invoked there; `deploy` keeps it — `build-llm-artifact.sh` runs it), the
`mdbook-linkcheck` download is pinned (`MDL_SHA256=18cebca9…18ef`) and verified before
`unzip` in both jobs with a `::error title=Checksum mismatch::` that names the expected
digest, and `paths:` now names `docs/book.toml` (a root `book.toml` does not exist) plus
`.github/workflows/docs.yml`, `scripts/build-llm-artifact.sh` and `mise.toml`.
Digest provenance: the v0.7.7 release publishes NO checksums asset and its three assets
report `digest: null` through the releases API, so the pin was computed from the pinned
asset itself — downloaded twice with independent `curl` runs, both `18cebca9…18ef` and
5228777 bytes (the size the release API reports), archive = `mdbook-linkcheck` + README +
LICENSE; the comparison was then exercised locally in both directions (pinned == actual
passes, a byte-mutated copy is rejected). It is a COMPUTED tripwire against a swapped or
truncated download — not an upstream attestation, and upstream compromise is not covered.

L7 (evidence — the folded `rust-version` gate is sound, the substitution question answered). Folding the check into
`change-scope` compares the runner's ambient `rustc` instead of one installed by `dtolnay/rust-toolchain`, so the
question was whether that changes the verdict. Measured, not assumed:

- `Cargo.toml` `[workspace.package] rust-version = "1.100"`; `rust-toolchain.toml` pins the same `1.100`.
- The runner image the failing run reported (`ubuntu-26.04`, version `20261122.9.1`) ships **Cargo 1.100.0 /
  Rustup 1.29.3** per its own readme
  (`raw.githubusercontent.com/actions/runner-images/ubuntu26/20261122.9/images/ubuntu/Ubuntu2604-Readme.md`).

So `INSTALLED (1.100.0) >= REQUIRED (1.100)` holds, and `change-scope` compiles the planner with the very same
binary it measures. Two residual facts worth keeping: the comparison pairs a major.minor string against
`rustc --version`, so a future image that regresses below 1.100 fails the plan job loudly (which is the wanted
direction), and a drift between the image's rustc and `rust-toolchain.toml` is invisible here — it never was this
check's job, `scripts/check_toolchain_drift.sh` guards the pin text.

L8 (T2, `docs_only` not `run_code_jobs`): `doc-quality` is gated on the plan's
`docs_only`, never on `run_code_jobs`. The classifier's `docs_only` is the only flag that
separates a docs-only diff from a CI-only one — both set `run_code_jobs=false` — so gating
on the latter would switch rustdoc off for a `.github/**` or `scripts/**` diff, which is
wrong: such a diff can still change what `cargo doc` renders (feature lists, doc comments
reached through cfg, doctest snippets). The planner ALREADY published `docs_only`
(`full_scope` hardcodes `false`, `emit_path_plan` emits `kv_or(kv, "docs_only", "false")`),
so T2's step 1 needed no code change — only the exposure. `change-scope.outputs.docs_only`
→ `doc-quality` `if: needs.change-scope.outputs.docs_only != 'true'` (with the
`needs: [change-scope]` it never had) → gate: narrow scope requires `success` unless
`DOCS_ONLY=='true'`, where it requires exactly `skipped`; full scope still requires
`success` from every producer. Fail-closed: `[ "${DOCS_ONLY:-false}" = "true" ]`, so an
empty or unreadable output takes the strict branch and a missing output can never relax
the gate. Three assertions added to `scripts/test_ci_plan.sh` (48 now): docs-only diff →
`docs_only=true`; a `crates/**/*.rs` diff → `docs_only=false`; a classifier that answers a
usable plan WITHOUT the key → `false`. The third was proved RED-capable by mutating a
scratch copy of the planner's path-aware default to `true`: the assertion failed
(`expected docs_only=false, got 'true'`, 47 passed / 1 failed, rc=1) and the unmutated
tree passes 48/48.

L9 (T4, cache keys and mutation modes): `repo-guards` now takes the #3187 composite cache
(`cache: "true"`, `cache-save-if: ${{ github.ref == 'refs/heads/main' }}` — the same
call `code-quality` already makes) plus an `actions/cache` entry for
`tools/intra-crate-lint/target`, which the workspace-scoped rust-cache cannot cover because
the tool is a standalone cargo project. Key:
`intra-crate-lint-${{ runner.os }}-${{ hashFiles('tools/intra-crate-lint/Cargo.lock') }}-${{ hashFiles('rust-toolchain.toml') }}`,
restore prefix `intra-crate-lint-${{ runner.os }}-`; action SHA `caa29612…` — the same
`actions/cache` rev the three Miri sysroot caches in ci.yml pin, so no new SHA family was
introduced. Mutation modes: `pull_request` runs `scripts/test_guard_coverage.sh
--no-mutation` (structure, wiring and markers only — required-check-safe), and every other
event — push to main/develop, `merge_group`, `schedule`, `workflow_dispatch` — runs the
full mutating harness. Two steps with disjoint `if:` carry the mode in their NAME
(`… (--no-mutation, pull_request)` / `… (full mutation run)`) and echo it again in the log,
so a reader never guesses; only the mutation RUNS differ, the violation set is identical.

L10 (decision — `merge_group` joins the no-mutation set). S4 says "take the mutation harness off the per-PR path";
the merge queue is per-PR traffic that a human waits on, so it takes `--no-mutation` with `pull_request`. The full
mutating harness now runs exactly where a landed regression needs proving and no PR latency is at stake: `push` to
main/develop, `schedule`, `workflow_dispatch`. Both steps stay mutually exclusive (`== 'pull_request' ||
== 'merge_group'` / `!= 'pull_request' && != 'merge_group'`), so every event the job can run on is covered once.
