# CI/CD audit verification — `XaviCodeDev1000/webfang`

Independent verification of the external static audit *"Auditoría Integral de GitHub Actions y
CI/CD"*. Verified against **commit `3ab24a31`** on branch `chore/ci-audit-verification`, created
from `main` at that same commit (`main`'s working tree is clean, so both trees hold identical
bytes for every file reviewed here).

The audit's own numbers are reproduced where they hold and corrected where they do not. Nothing
below is taken from the audit's prose: every claim was re-derived from the code.

> **Snapshot notice.** Every line number in this document is a `3ab24a31` line number. Three
> remediation PRs have moved the files since (`.github/workflows/ci.yml` above all, with #3187
> folding `toolchain` into `change-scope`, #3191 deleting the `release` job and #3200 rewriting the
> `mutants` job conditions). Re-resolve every anchor in the current tree before citing one; when a
> citation has to be stable, cite the symbol or the job name and the `origin/main` SHA, never the
> line.

### Method

1. **Parent (inline):** the flagship mechanisms read line by line — provenance lineage (L1.3),
   the Miri-tracker open/close path across `ci.yml` ↔ `ci-health.yml`, the advisory allowlist
   contract, and `.github/support.json`.
2. **Two read-only explorers:** one over the release/notify findings (H-01…H-08), one over the
   security/SLO/maintainability claims (S1…S12). Every verdict cites `path:line`.
3. **Tooling the audit could not run.** The audit declared `actionlint`, `zizmor` and
   `shellcheck` unavailable in its sandbox. All three exist on this workstation and were run here
   (§4), plus the repository's own structural self-tests.

Verdicts: **CONFIRMED** (mechanism reproduced) · **PARTLY** (facts hold, impact/severity
overstated or a cited line/mechanism is wrong) · **REFUTED** · **LATENT** (real in code, but not
reachable in the repository's current state).

---

## 1. Verdict summary

| ID | Audit severity | Verdict | Reason in one line |
|---|---|---|---|
| H-01 | Critical | **LATENT** | `EXPECTED_LINE="main"` is hardcoded, but no line declares a `support/*` branch (`"branch": null` everywhere in `.github/support.json`), so nothing is blocked today. |
| H-02 | Critical | **CONFIRMED** | `ci.yml:notify` still opens the *retired* title `Scheduled CI failed on main`; `ci-health` closes on a subtitle key that matches it, and `close_mine` closes anything carrying the `ci-health` label. |
| H-03 | High | **CONFIRMED** | No `concurrency:`, no `timeout-minutes` in `release.yml`; `publish` runs `gh release create` unconditionally; asset listing unpaginated. Arithmetic corrected: 30 is the current-era inventory only. |
| H-04 | High | **PARTLY** | The constant's stated justification is two toolchain generations stale; that a tag actually loops on `E0463` is not provable from this tree. |
| H-05 | High | **PARTLY** | Facts hold; "contradicts the documented decision" is wrong — that decision is scoped to `ci.yml`'s own cross-platform lane. |
| H-06 | High | **CONFIRMED** | `concurrency:` sits inside the `release-plz-pr` job only; no `timeout-minutes` anywhere in the file. |
| H-07 | High | **PARTLY** | The five jobs are unshielded, but the repo already models this deliberately (`feature-matrix|visible-red`), and three of them are planner-gated. "False issue" overstates a genuinely failed run. |
| H-08 | High | **PARTLY** | No pagination — confirmed; `--json id,ref` not `id,key`; the job *does* have `timeout-minutes: 10`. |
| S1 | High | **PARTLY** | 100 % pinned, but **175** `uses:` refs in **18** files, not 158/19 (`cache-hygiene.yml` has none). |
| S2 | High | **CONFIRMED** | Zero untrusted interpolation in `run:`; 19 internal `${{ }}` uses remain. |
| S3 | Medium | **CONFIRMED** | No `.github/dependabot.yml`; `actions/checkout` 2 SHAs, `dtolnay/rust-toolchain` 3, `taiki-e/install-action` **6**. |
| S4 | Medium | **PARTLY** | No checksum — confirmed; the mechanism is `curl -o` + `unzip`, not `curl | tar -xz`. |
| S5 | Medium | **CONFIRMED** | `stable` floating in `code-quality`; `nightly` unpinned in `sanitizers.yml` against a pinned `nightly-2026-08-27` elsewhere. |
| S6 | Medium | **PARTLY** | Real least-privilege gaps on two sides; the fork-failure mechanism is `gh api POST …/labels` (`scripts/auto_label_type.sh:175`), and `ci.yml:2329` **does** give the release job `permissions: contents: read`. |
| S7 | Medium | **PARTLY** | 22/69 jobs without `timeout-minutes` — exact; workflows without workflow-level `concurrency:` are **9**, not 7. |
| S8 | Medium | **CONFIRMED** | SC-09 gate exists (`ci.yml:198`); **19** violating lines, not 17 — and zizmor independently flags two of them at medium. |
| S9 | Medium | **CONFIRMED** | The `docs-only` 3-min/no-cargo SLO is unreachable: `repo-guards` and `doc-quality` are gate producers with no scope and no cache, `mutants-pr-prepare` runs on every PR. |
| S10 | Medium | **CONFIRMED** | `webfang-linux-x86_64` has zero consumers; `rustdoc-markdown` compiled and never invoked in `validate`; `docs.yml` paths filter lists a non-existent root `book.toml`. |
| S11 | Low | **CONFIRMED** | Monday 03:00 ×3, 06:00 ×2, 07:00 ×2 — real; nuance: `fuzz.yml` and `bug-discovery.yml`/`ci-health.yml` are *daily*, so they collide on Mondays rather than being Monday crons. |
| S12 | Low | **PARTLY** | All defects real; **three cited line numbers wrong** (`ci.yml:1807` not `1787`, `ci-health.yml:69` not `108`, `cache-hygiene.yml:9` not `11`), and `stale.yml:33` contradicts its own "we follow tags" comment. |
| Tooling | — | **PARTLY** | actionlint/zizmor/shellcheck run here (§4). The "clean up 17 `run:` expressions" ask is defensible; the implicit "shellcheck is clean" is **REFUTED**: 30 findings today. |

Net: of 20 findings, **9 confirmed as stated**, **10 confirmed in substance but with a wrong
number, line, mechanism or severity**, **1 latent rather than active**. No finding is refuted
outright.

---

## 2. The two critical findings

### H-01 — support-line provenance: real, latent, currently unreachable

Evidence (parent-verified):

- `scripts/check_release_provenance.sh:210` — `EXPECTED_LINE="main"` (introduced in `5a95c154`).
- `scripts/check_release_provenance.sh:215-218` — `LINEAGE_REF="${PROV_LINE_REF:-origin/$EXPECTED_LINE}"`,
  then `if ! git merge-base --is-ancestor "$EXPECTED_SHA" "$LINEAGE_REF" … exit 1` (L1.3).
- `release.yml:148` — `PROV_LINE_REF: origin/main`.
- `cut-patch-tag.yml:66` — `support/*) ;;`; `:122` — `gh workflow run release.yml`.

The audit is right about the mechanism: a genuine backport commit is not an ancestor of
`origin/main`, so L1.3 fails closed *after* the tag has been pushed. Two facts change its
severity:

1. **`.github/support.json` declares no support branch at all.** Every line carries
   `"branch": null`; 9.2 is `STABLE` and 9.1 is `MAINTENANCE`, both released from `main`. A
   `support/*` branch is created on demand (AGENTS.md) and none exists today, so the trap is armed
   but not sprung.
2. The in-code comment (`scripts/check_release_provenance.sh:208-209`: *"a support/\* line is out
   of scope until one exists"*) is therefore **still accurate**. The defect is not a stale comment;
   it is that `cut-patch-tag.yml` exists, demands `support/*`, and the provenance gate has no
   inventory-driven lineage rule. The two files were built for different worlds.

Correct fix, sharper than the audit's: derive the accepted lineage from `.github/support.json`
plus the tag's `vX.Y.` prefix, and reject any line not in that inventory, so the rule is
inventory-driven instead of a literal `main`. Secondary and still valid: `cut-patch-tag.yml:54`
pins `actions/checkout@11d5960a…` while `release.yml:129` and 58 other call sites pin
`fbc6f399…`; and neither job (`tag:` `:45`, `dispatch:` `:97`) has `timeout-minutes`.

### H-02 — the Miri tracker is opened under a retired key and swept by the observer

Confirmed at mechanism level; the sharpest finding of the audit. Chain, all parent-verified:

1. `ci.yml:2418`, `:2510`, `:2606` — job-level `continue-on-error: true` on `miri`,
   `miri-infra-fast`, `miri-infra-slow`, so a scheduled run whose only red is Miri concludes
   `success` at workflow level.
2. `ci.yml:2152` — `TITLE: "Scheduled CI failed on main"`. When Miri is red, `miri-report`
   creates that issue with `--label "ci-health" --label "automated"` (`:2177`), after a real
   per-job API read (`#1633`, `#2836`). The *in-job* self-close is guarded by
   `steps.miri-report.outputs.miri_red != 'true'` (`#1510`).
3. `ci-health.yml:137` — `CI_CLOSE_KEY: "CI failed on main"`; `:453-462` — on
   `PAYLOAD_CONCLUSION = success` for workflow `CI`, `close_mine "$CI_CLOSE_KEY" "$RUN_URL"`.
4. `scripts/ci-health-close.sh:40` — `gh issue list --state open --search "${title} in:title"`;
   `:56` — closes every hit whose labels contain `ci-health` (`grep -qx "$label"`).

GitHub's `in:title` search ANDs words, so `"CI failed on main"` matches
`"Scheduled CI failed on main"`, and that issue carries `ci-health`. The observer closes the Miri
tracker on the next scheduled run.

The nuance the audit missed: **this is the retirement path working correctly on the wrong
target.** `ci-health.yml:122-137` documents the close key as a *subtitle* chosen so that "one
green run retires the origin-qualified trackers AND the ones left under the retired title", and
`:150` keeps `RETIRED_TITLE_CI: "Scheduled CI failed on main [ci-health]"` for detection only. The
design assumes nobody opens the retired key any more. `ci.yml:notify` still does — and without the
`[ci-health]` suffix, so the retired-key *detection* does not even recognise it.

Therefore the smallest correct fix is not "add labels" and not "rename the key in ci-health": make
`ci.yml:notify` stop writing a title that is a subtitle of `CI_CLOSE_KEY`. Either retire
`miri-report` and let the observer read advisory job conclusions itself, or open the tracker under
a non-colliding key (e.g. `[miri-advisory] Miri red on main ({origin})`). The three secondary
defects survive that fix and belong in the same change:

- `ci.yml:2129` — `needs: [gate, code-quality, tokio-console-smoke, feature-matrix, mcp, miri,
  miri-infra-slow]` omits `miri-infra-fast`, so the per-job read can see `Miri infra fast` still
  `in_progress` and skip it — the race `#2836` meant to close.
- `ci.yml:2183-2188` — the `if: failure()` fallback opens the same title **without**
  `--label "ci-health"`, so a genuine scheduled failure is outside `close_mine`'s reach (it prints
  `Skip #N: missing label ci-health`) and never closes itself.
- `ci-health.yml:1` — header still says `SHIPS DORMANT`.

---

## 3. Release path

### H-03 — `release.yml`: no serialization, no ceilings, no idempotency

- Jobs at `:104 preflight`, `:195 build`, `:491 mcp-smoke`, `:546 checksums`, `:587 attest`,
  `:731 sign`, `:811 publish`, file ends at `:1104`. **No `concurrency:` and no
  `timeout-minutes` anywhere in the file** (direct search, not inference).
- `release.yml:1097` — `gh release create "$TAG" \` with no existence check, no `gh release view`,
  no 422 handling anywhere in the file. Meanwhile `scripts/ensure-release.sh:220/:222` explicitly
  detects `Release $TAG exists but is incomplete` and re-dispatches `release.yml` (`:240`, `:254`):
  the repair path exists and the receiving path cannot serve it.
- `scripts/ensure-release.sh:199` — `gh api "repos/…/releases/${release_id}/assets"`, no
  `--paginate`, no `per_page`.

Arithmetic correction: 30 is the **current-era** inventory (`EXPECTED_ASSETS` has 15 entries at
`:80-95`, doubled by `.sigstore.json`; older eras need 14 and 10). So the default 30-item page is
a landmine armed *exactly* at the current inventory, not a truncation happening today. Fix order:
`--paginate` (free), then workflow `concurrency:`, then per-job `timeout-minutes`, then idempotent
publish (`gh release upload --clobber` + `gh release edit`).

### H-04 — stale `REBUILDABLE_FROM_TAG` (**PARTLY**)

- `scripts/ensure-release.sh:127` — `REBUILDABLE_FROM_TAG="v7.0.0"`, justified at `:122` as *"the
  first tag pinning 1.91.1, the line release.yml installs"*.
- Reality: `rust-toolchain.toml:6` — `channel = "1.100.0"`; `release.yml:239` —
  `toolchain: 1.100.0`; `Cargo.toml:16` — `rust-version = "1.100"`.

The drift is proven: the constant's stated justification is two toolchain generations stale. That
any tag in `[v7.0.0, 9.2.x)` actually loops on `E0463` is **not** provable without tag history
(this clone has no local tags for those releases), so the audit presented an inference as an
effect. Take the audit's own second option: have `release.yml:build` read the channel from the
checked-out `rust-toolchain.toml` before `rustup target add`, which deletes the constant's reason
to exist.

### H-05 — cross-platform sandbox on every PR (**PARTLY**)

Confirmed: `cross-platform-sandbox.yml:17` (`pull_request:`, no `paths:`), `:26`
(`cancel-in-progress: false`), `:53-54` / `:70-71` (`macos-latest` / `windows-latest`,
`timeout-minutes: 45`), no `Swatinem/rust-cache`, no `continue-on-error`.

But the decision cited does not apply: `#2342` lives at `ci.yml:1579-1581` and governs
**`ci.yml`'s own `test-crossplatform` job** ("this lane runs on push, schedule and
workflow_dispatch — NOT on pull_request"), enforced at `:1632`. `cross-platform-sandbox.yml` is a
separate, deliberately out-of-gate evidence run. What survives is the cost argument: two cold OS
builds per PR with no cache, no path filter, no cancellation.

### H-06 — `release-plz.yml` serialization (CONFIRMED)

`concurrency:` sits at `:174` **inside** the `release-plz-pr` job (`:152`), absent from
`release-plz-release` and from workflow level; no `timeout-minutes` in the file. Moving the block
to workflow level is a one-line fix, and it changes semantics on purpose: a merged PR's release
run queues behind an in-flight PR run.

### H-07 — unshielded non-gate jobs (**PARTLY**)

`ci.yml:2056` — `gate.needs` is 15 jobs (`change-scope, toolchain, repo-guards, artifact-guards,
merge-metrics-guards, fmt, clippy, code-quality, test-core, test-full, test-release-provenance,
obscura-hybrid, security, doc-quality, coverage`). Only four jobs carry `continue-on-error: true`:
`miri` (`:2393`/`:2418`), `miri-infra-fast` (`:2491`/`:2510`), `miri-infra-slow` (`:2590`/`:2606`),
`flake-detection` (`:2764`/`:2769`). So `feature-matrix`, `test-crossplatform`, `cfg-windows-lint`,
`tokio-console-smoke`, `mcp`, `release`, `notify` are unshielded.

The repository already names that state and enforces it: `scripts/test_ci_gate_structure.sh:209`
— `feature-matrix|visible-red|… its red reaches the run, not the gate`, and `:198-204` states the
lesson outright (five entries used to say "advisory" while carrying no `continue-on-error`,
*"which is not a tolerant guard but a red nobody's gate sees"*). The harness requires every
exemption to carry a syntactic condition and re-announces visible-red on every run; it passes here
(28 assertions + 10 self-tests).

Corrections: `test-crossplatform`, `cfg-windows-lint` and `mcp` only reach the run under their own
planner conditions (`needs_crossplatform == 'true'`, `needs_mcp == 'true'`), so they are not
per-PR poison; and `ci-health` opens its issue only for a genuinely failed run
(`CI failed on main ({origin}) [ci-health]`), so "false issue" overstates. The surviving concern
is the audit's second one, and it is real: a *flaky* non-gate job turns a green gate into a red
workflow, and the observer can only tell the difference from the body text
(`Gate may be green (W-02)`).

### H-08 — `cache-hygiene.yml` (**PARTLY**)

`:32` — `gh cache list -R "$GITHUB_REPOSITORY" --limit 100 --json id,ref` (no pagination; the
audit's `id,key` is wrong, the field is `ref`); `:18-20` — workflow-level
`permissions: actions: write` + `pull-requests: read`; no `concurrency:`. The job *does* carry
`timeout-minutes: 10` (`:26`), unmentioned by the audit. Replace with
`gh api --paginate "repos/$GITHUB_REPOSITORY/actions/caches?per_page=100"`.

---

## 4. Tooling evidence the audit could not produce

The audit declared `actionlint`, `zizmor` and `shellcheck` absent. They are installed here
(`mise`/`aqua`), so the dynamic half of its own recommended verification ran in this session:

```text
actionlint 1.7.12   → exit 1; 30 findings, ALL of them shellcheck-integration reports
                      (SC2086 dominant, SC2010, SC2012, SC2126 in fuzz.yml / mutants.yml).
                      Zero schema, expression, needs or deprecated-input findings.
zizmor 1.30.1       → 106 findings, 2 ignored, 100 suppressed by inline `zizmor: ignore`.
  --offline           Visible: 2 medium `template-injection` (mutants.yml:229, :233),
                      2 informational `template-injection` (ci.yml:2810, mutants.yml:288).
shellcheck 0.11.0   → exit 1; 30 findings (26 warning, 4 note, 0 error) across scripts/*.sh:
  -x scripts/*.sh     seed_recipe.sh 6, ci_fast_gate.sh 6, test_seed_publish_atomicity.sh 4,
                      test_artifact_llm_bundle.sh 2, seed_target.sh 2, + 8 files with 1 each.
repo self-tests     → scripts/test_ci_gate_structure.sh: PASS (28 assertions, 10 self-tests)
                      scripts/test_guard_coverage.sh --no-mutation: PASS (35 guards wired)
```

Three conclusions that change the audit's framing:

1. **The workflows are structurally clean.** Zero actionlint-native findings across 19 files means
   no invalid schema, context, `needs` or deprecated input. The audit's inventory defects (missing
   `timeout-minutes`, missing `concurrency:`) are *policy* gaps that actionlint does not police —
   which is precisely why `scripts/test_ci_gate_structure.sh` exists and passes.
2. **SC-09 has real teeth, and the repo's own linter agrees.** zizmor independently flags
   `${{ }}`-in-`run:` as `template-injection` at medium confidence on `mutants.yml:229/:233` — the
   same lines the audit listed. The values (`matrix.shard`) are internal, so this is
   correctness-of-practice, not an exploit; but "the linter we already run in `ci.yml:security`
   flags our own rule violations" is a stronger argument than the audit made.
3. **One implicit audit claim is refuted:** it recommended `shellcheck -x scripts/*.sh` as if it
   were clean noise-free evidence. It returns 30 findings today, so gating on it needs a baseline
   file — the pattern the repo already uses in
   `scripts/check_intra_crate_direction_allowlist.txt`.

---

## 5. Security, supply chain, permissions

- **S1 (count corrected, substance confirmed):** **175** `uses:` references across **18** workflow
  files, all 40-hex SHA-pinned, zero floating tags. `cache-hygiene.yml` contains no `uses:` at all,
  which is why the audit's "158 in 19 files" cannot both be right.
- **S2 (CONFIRMED):** no `pull_request.title/body`, `head_ref` or comment interpolation inside
  `run:`. The `ci-health.yml` event path routes everything through `env:` (e.g. `:229`
  `EVENT: ${{ github.event_name }}`). Rule documented at `ci.yml:198` (SC-09) and `ci.yml:218`.
- **S3 (CONFIRMED):** no `.github/dependabot.yml|yaml`. Divergent pins:
  `actions/checkout` ×2 (`fbc6f399…` = 59 sites, `11d5960a…` = 1 site, `cut-patch-tag.yml:54`);
  `dtolnay/rust-toolchain` ×3 (`6bed0761…` 33 sites, `be39649a…` 3, `02cb101e…` 3);
  `taiki-e/install-action` ×**6** (`94c31af3…` 4, `e88e69ec…` 7, plus 4 single-use SHAs). Six
  pins of one action in one repository is the actionable half of this finding.
- **S4 (PARTLY, mechanism corrected):** `docs.yml:66-69` and `:146-152` download
  `mdbook-linkcheck.x86_64-unknown-linux-gnu.zip` (v0.7.7) with `curl -fsSL -o` + `unzip -o` and
  **no checksum** — the vuln is identical, the mechanism is a zip, not a `tar.gz` pipeline. The
  contrast with the repo's own standard stands: `ci.yml:1051-1052` (shellcheck SHA256),
  `:1079-1082` (zizmor), `:1981-1986` (`OBSCURA_SHA256`).
- **S5 (CONFIRMED):** `ci.yml:1373` `rustup toolchain install stable --no-self-update --profile
  minimal` in `code-quality`, while the repo pins `1.100.0`; `sanitizers.yml:66` +
  `RUSTUP_TOOLCHAIN: nightly` (`:20`) + `dtolnay/rust-toolchain@be39649a…` (`:26`) unpinned,
  against `ci.yml:2455 toolchain: nightly-2026-08-27`.
- **S6 (PARTLY):** `pr-validation.yml:9-10` global `pull-requests: read` + `issues: read` are dead
  (all four jobs re-declare their own block); the fork-failure path is
  `scripts/auto_label_type.sh:175` `gh api --method POST "repos/$REPO/issues/$PR_NUMBER/labels"`, not
  `gh pr edit`; `benches.yml:40` and `bug-discovery.yml:14` do lack workflow-level `permissions:`.
  **Refuted sub-claim:** `ci.yml:2329` gives the release job its own `permissions: contents: read`.
- **S7 (PARTLY):** **22** jobs without `timeout-minutes` (exact): `release.yml`×7,
  `pr-validation.yml`×4, `release-plz.yml`×2, `cut-patch-tag.yml`×2, `bug-discovery.yml`×2,
  `sanitizers.yml`×2, `mutants.yml: report`, `stale.yml: stale`, `ci.yml: clippy`. Workflows
  without workflow-level `concurrency:` are **9**, not 7: `release.yml`, `sanitizers.yml`,
  `stale.yml`, `release-plz.yml`, `pr-validation.yml`, `external-link-report.yml`,
  `cut-patch-tag.yml`, `cache-hygiene.yml`, `bug-discovery.yml`.
- **S8 (CONFIRMED, count corrected):** the SC-09 gate is `ci.yml:198`. **19** violating lines, not
  17: `ci.yml:2479, 2657, 2810`; `release.yml:298, 307, 1045`; `mutants.yml:229, 233, 287, 288,
  290, 309, 310, 311, 364, 368, 373, 374, 375`. The audit missed three `release.yml` sites and one
  `mutants.yml` site.
- **S12 supply-chain hygiene:** all defects real (`ci.yml:1807` `… nasm nasm`; `apt-get install -y
  cmake` with no preceding `update` at `sanitizers.yml:68`, `fuzz.yml:60`, `mutants.yml:208`,
  `:341`), but three cited lines are wrong and one finding gets stronger: the "repo pins actions by
  tag" comment survives at `cache-hygiene.yml:9`, `ci-health.yml:69`, `stale.yml:9-10` — and
  `stale.yml:33` `uses: actions/stale@5bef64f1…` contradicts the comment two dozen lines above it.

---

## 6. SLO, performance, cost

- **S9 (CONFIRMED — this is the most defensible medium finding).** `docs/ci-slo.md:18` commits to
  `| Docs-only | 3 min | Docs-only changes: cheap validation, no cargo |`. Against it:
  `repo-guards` (`ci.yml:224`) is a `gate.needs` producer with no `Swatinem/rust-cache`, building
  `tools/intra-crate-lint` cold (`:255`), fetching the full graph (`:389 cargo fetch --locked`) and
  running the mutation harness (`:1204`, `:1212`) on every PR; `doc-quality` (`:1932`) has **no**
  `if:` and runs `cargo doc` + `cargo test --doc` unconditionally; `mutants-pr-prepare`
  (`mutants.yml:115`) runs on every PR and `merge_group` with `fetch-depth: 0` (`:132`) and
  `cargo-mutants@27.1.0` installed, only to discover an empty diff. A docs-only PR therefore pays
  a cold Rust tool build, a full fetch and a mutation harness — structurally incompatible with
  "no cargo, 3 min".
- **S10 (CONFIRMED).** `ci.yml:2344` builds `--release --features "mcp"` and uploads
  `webfang-linux-x86_64` (`:2352`); the name has **no consumer** in the repo (only unrelated
  fixture strings in `scripts/test_archive_reproducibility.sh`). `coverage` (`:2675`) has no
  rust-cache and `needs: [test-full]`. `docs.yml:88-89` and `:172-173` compile
  `cargo install rustdoc-markdown --version 0.91.0 --locked`; in `validate` nothing invokes it.
  Paths filter (`docs.yml:19-23`) lists a non-existent root `'book.toml'` (the real file is
  `docs/book.toml`) and omits `.github/workflows/docs.yml`, `scripts/build-llm-artifact.sh` and
  `mise.toml`.
- **S11 (CONFIRMED with nuance).** Monday UTC collisions are real: 03:00 —
  `mutants.yml:88` (`0 3 * * 1`), `sanitizers.yml:4` (`0 3 * * 1`), `fuzz.yml:29` (`0 3 * * *`,
  daily, hence colliding on Mondays); 06:00 — `bug-discovery.yml:4` (`0 6 * * *`) vs
  `stale.yml:21` (`0 6 * * 1`); 07:00 — `ci-health.yml:78` (`0 7 * * *`) vs
  `external-link-report.yml:19` (`0 7 * * 1`). The audit's "all three at 03:00 on Mondays" is right
  in effect and wrong in shape for the two daily ones. Also worth noting the quieter slots it did
  not list: `ci.yml:63` `0 0 * * 1`, `benches.yml:25` `30 4 * * *`, `cache-hygiene.yml:15`
  `0 5 * * 1`, `release-reconcile.yml:24` `23 6 * * *`, `release-branch-cleanup.yml:44`
  `7 8 * * *`.

---

## 7. Maintainability

- **Duplication is real and now measurable.** 22/69 jobs repeat the
  checkout + toolchain + rust-cache + install-action + Linux deps prologue; no `.github/actions/`
  exists. An `setup-rust-env` composite is the only change here that *reduces* the 7,150-line
  surface instead of adding to it.
- **Comments that lie (highest value per line changed):** `ci-health.yml:1` `SHIPS DORMANT`
  (active via `workflow_run` and `schedule`); the "we follow tags, not SHAs" convention at
  `cache-hygiene.yml:9`, `ci-health.yml:69`, `stale.yml:9-10`; `cut-patch-tag.yml:54`'s checkout pin
  with no `# vX` comment, unlike 59 other call sites.
- **`gh issue list` without `--limit`:** `ci.yml:2175, 2179, 2186, 2190, 2200`;
  `ci-health.yml:425, 434, 542, 569`. Default is 30, so a busy tracker can silently fall out of the
  lookup window and a second issue gets opened.
- **`vendor/arapuca/.github/workflows/{ci,release}.yaml`** exist and are inert (outside
  `.github/workflows/`); they are already excluded from the workspace, so the only risk is an
  auditor mistaking them for active work.

---

## 8. Corrections ledger (what to distrust in the original audit)

| Audit said | Reality |
|---|---|
| 158 `uses:` refs in 19 files | **175** refs in **18** files (all pinned) |
| 7 workflows without `concurrency:` | **9** |
| 17 SC-09 violating lines | **19** (`+release.yml:298, 307`; `+mutants.yml:233`) |
| `ensure-release.sh` reads `id,key`, 30 assets "currently truncated" | Reads `id,ref`; 30 is the current-era inventory, so the page limit is latent |
| `cross-platform-sandbox` contradicts `#2342` | `#2342` is scoped to `ci.yml:test-crossplatform`; the sandbox workflow is deliberately out-of-gate |
| Advisory jobs poison `CI` → "false issue" | The run genuinely fails; the repo models this as `visible-red`, and 3 of the 5 jobs are planner-gated |
| Fork labelling fails via `gh pr edit --add-label` | Via `gh api --method POST …/labels` in `scripts/auto_label_type.sh:175` |
| `ci.yml:release` inherits implicit permissions | It declares `permissions: contents: read` (`:2329`) |
| `mdbook-linkcheck` via `curl … | tar -xz` | `curl -o` + `unzip` |
| `ci.yml:1787`, `ci-health.yml:108`, `cache-hygiene.yml:11`, `stale.yml:5` | `ci.yml:1807`, `ci-health.yml:69`, `cache-hygiene.yml:9`, `stale.yml:9-10` |
| `shellcheck` is clean, run it as evidence | 30 findings today (26 warning, 4 note); needs a baseline before it can gate |

---

## 9. Delivery plan — five reviewable PRs (revised after owner review)

The first draft of this section was ordered by *risk* and got the *effort* order wrong in four
places. Fixed here, each named so the reasoning is auditable:

- **(A) The composite action moves from last to the middle.** The draft added `Swatinem/rust-cache`
to four jobs in P1/P2 and extracted `.github/actions/setup-rust-env` in P3 — the same 22 jobs
edited twice. The action now comes first inside its PR and the cache work happens once.
- **(B) H-02 gets one decision, not two options.** Offering "retire `miri-report` *or* rename the
key" invites a stalemate on the only finding that is actively destroying signal today. Decision
taken below: rename now, migrate later.
- **(C) H-01 stops being "documented only".** Deferring it to "when the first `support/*` branch is
created" leaves the trap armed for exactly the moment nobody reads audits: a security backport cut
under pressure. It is wired in PR 2, and if PR 2 must stay tiny, it gets a fail-fast guard instead —
never just prose in this file.
- **(D) actionlint/shellcheck is an enabling step, not cosmetic cleanup.** The repo cannot gate on
actionlint while it exits 1. The cleanup lands first, as its own commit, then the gate flips.

| PR | Theme | Findings | Depends on | Size |
|---|---|---|---|---|
| 1 | Stop the Miri signal loss | H-02 | — | ~10 lines |
| 2 | Release integrity | H-03, H-04, H-01, H-06 | — | M |
| 3 | One setup prologue: composite action + pins + Dependabot | A, S1, S3, S5, H-05, H-08 | — | M |
| 4 | The `docs-only` SLO | S9, S10 | PR 3 (reuses the composite) | M |
| 5 | Hygiene: SC-09, shellcheck/actionlint, cron, messages | S8, S11, S12, D | PR 5's own cleanup commit first | L |

Each PR still needs an approved linked issue and exactly one `type:*` label (AGENTS.md); that
sequence is the owner's call, not part of this document.

### PR 1 — Stop the Miri signal loss (do this today)

Rename, do not redesign:

1. `ci.yml:2152` — `TITLE: "[miri-advisory] Miri red on main"`. The load-bearing property: the new
title shares **no** term with `CI_CLOSE_KEY: "CI failed on main"` (it lacks both `CI` and
`failed`), so `scripts/ci-health-close.sh:40` stops matching it. All four uses of `TITLE` inside
the job move together (`:2175`, `:2179`, `:2186`, `:2190`, `:2200`).
2. `ci.yml:2129` — add `miri-infra-fast` to `needs:`; this closes the `#2836` read race where
`Miri infra fast` is still `in_progress` when the per-job API read runs.
3. `ci.yml:2186` — add `--label ci-health --label automated` to the `if: failure()` fallback, so a
genuine scheduled failure is inside `close_mine`'s reach and can self-close.
4. `ci-health.yml:1` — drop `SHIPS DORMANT`.

Deliberately **not** in this PR: touching `ci-health.yml`'s close logic. The observer contract is
load-bearing for three other trackers (`TITLE_DISCOVERY`, `TITLE_BENCH`) and a rename already
fixes the collision. The migration "`ci-health` reads advisory job conclusions, `ci.yml` stops
managing issues entirely" is architecturally cleaner and belongs in its own review, with the
observer's `PAYLOAD_CONCLUSION` path in front of a reviewer.

Verification: `bash scripts/test_ci_gate_structure.sh` (the `notify` allowlist entry must stay
valid), plus one `workflow_dispatch` of `ci.yml` is *not* enough — the observable requires a
`scheduled` run. Until then, assert the invariant statically: the two titles must not share the
terms of `CI_CLOSE_KEY`, which is a two-line check worth adding next to the existing SC-09 guard.

### PR 2 — Release integrity

1. `scripts/ensure-release.sh:199` → `--paginate` with `?per_page=100` and `jq -s 'add'` over pages.
2. `release.yml`: workflow `concurrency:` keyed by tag; `timeout-minutes` on all seven jobs;
   idempotent `publish` (`gh release view` first → `upload --clobber` + `release edit`).
3. `release.yml:build` reads `channel` from the checked-out `rust-toolchain.toml` before
   `rustup target add`, after which `REBUILDABLE_FROM_TAG` (`ensure-release.sh:127`) is deleted
   rather than updated — the constant exists only to work around the mismatch this removes.
4. **H-01, wired now (option C).** `scripts/check_release_provenance.sh:210` derives its accepted
   lineage from `.github/support.json` plus the tag's `vX.Y.` prefix, rejecting any line absent from
   the inventory. The script already supports `PROV_LINE_REF` for synthetic-repo tests, so this is
   testable without GitHub. If this PR has to stay small, ship instead an explicit
   fail-fast at the top of `cut-patch-tag.yml` (`exit 1` naming this document) so the trap cannot
   fire silently under backport pressure — a loud stop beats a provenance failure *after* the tag
   is pushed.
5. `cut-patch-tag.yml`: unify the checkout pin to `fbc6f399…`, add `timeout-minutes` to both jobs.
6. `release-plz.yml`: `concurrency:` to workflow level, `timeout-minutes` on both jobs (H-06).

### PR 3 — One setup prologue (A)

1. Create `.github/actions/setup-rust-env` **first**, with the unified pins already inside it:
   `actions/checkout@fbc6f399…`, `dtolnay/rust-toolchain@6bed0761…`, `Swatinem/rust-cache`,
   `taiki-e/install-action` (one SHA), and the Linux GTK/OpenSSL/NASM block. Inputs: toolchain,
   cache key, extra components, `install-action` tool list.
2. Adopt it where this audit already asks for edits: `cross-platform-sandbox.yml` (+`paths:`
   filter, `cancel-in-progress` on PRs, H-05), `ci.yml:repo-guards`, `ci.yml:coverage`,
   `ci.yml:code-quality`. The cache work happens **once**, inside the action.
3. `.github/dependabot.yml`, weekly `github-actions`; then the pin collapse falls out of the
   action for new code and is applied to the remaining call sites: 6 `taiki-e/install-action` SHAs,
   3 `dtolnay/rust-toolchain` SHAs, 2 `actions/checkout` SHAs.
4. `cache-hygiene.yml`: `gh api --paginate …/actions/caches?per_page=100`, `concurrency:`, and move
   `permissions:` down to the job (H-08).

Sequencing invariant: PR 4 must land **after** PR 3, because it consumes the composite instead of
adding a fifth copy of the checkout/toolchain/cache prologue.

### PR 4 — The `docs-only` SLO

1. Fold `ci.yml:toolchain` into `change-scope`: it is a whole runner just to read two strings and
export them, and it currently blocks `fmt`, `clippy`, `test-core`, `security` and `obscura-hybrid`
while `test-full`, `test-crossplatform`, `cfg-windows-lint` and `test-release-provenance` already
skip it.
2. Scope `doc-quality` (`ci.yml:1932`) on the change plan, so a CI-only or docs-only PR stops
running `cargo doc` + `cargo test --doc`.
3. Gate `mutants-pr-prepare` (`mutants.yml:115`) on a diff filter: it clones `fetch-depth: 0` and
installs `cargo-mutants` on every PR to discover an empty mutant set.
4. `repo-guards` now has a cache (PR 3) — add a tool-binary cache for `intra-crate-lint`, and move
`scripts/test_guard_coverage.sh`'s mutation harness off the per-PR path (it is the third cold
compile in that job).
5. Delete `ci.yml:release` (`:2322-2392`): `webfang-linux-x86_64` has zero consumers.
6. `docs.yml`: drop `rustdoc-markdown` from `validate` (never invoked there), checksum the
`mdbook-linkcheck` download, fix the paths filter (`docs/book.toml` not `book.toml`;
add `.github/workflows/docs.yml`, `scripts/build-llm-artifact.sh`, `mise.toml`).

Proof for this PR is measurable, not declarative: a docs-only PR's wall time before/after. The SLO
line is `docs/ci-slo.md:18`.

### PR 5 — Hygiene, in two commits

1. **Commit 1, behavior-preserving and mechanical:** quote the variables behind the 30 shellcheck
   findings (`seed_recipe.sh` 6, `ci_fast_gate.sh` 6, `test_seed_publish_atomicity.sh` 4, …), and
   move the 19 SC-09 expressions out of `run:` into `env:` (`ci.yml:2479, 2657, 2810`;
   `release.yml:298, 307, 1045`; `mutants.yml:229, 233, 287, 288, 290, 309, 310, 311, 364, 368,
   373, 374, 375`). zizmor already reports two of these as medium `template-injection`, so the
   before/after is `zizmor --offline` output.
2. **Commit 2, flips the gate:** `actionlint -no-color` into `repo-guards`, plus `shellcheck -x`
   behind a baseline if anything non-mechanical remains (the pattern already exists in
   `scripts/check_intra_crate_direction_allowlist.txt`). Gating before the cleanup would land a red
   gate — that is the whole reason for two commits.
3. Guard messages that fire at the moment of confusion: `scripts/githooks/identity-gate.sh:71` and
   the `check_target_isolation.sh` caller should say *why* — "the `.envrc` must declare
   `export CARGO_TARGET_DIR=` (the `export` prefix is required by `wt_envrc_target`)" — with their
   tests updated. Cheapest documentation in the repo, because the reader needs it exactly when the
   deny fires.
4. `sanitizers.yml`: pin `nightly` to the date `ci.yml:2455` already uses, add a Miri sysroot cache,
   and drop the duplicated Miri module set that `ci.yml:miri-infra-*` covered three hours earlier.
5. Cron staggering from §6 (`mutants` / `sanitizers` / `fuzz` all 03:00 Monday; `bug-discovery` /
   `stale` 06:00; `ci-health` / `external-link-report` 07:00).
6. `cache-hygiene` pagination is in PR 3; here go the leftovers: `gh issue list --limit 100`
   (`ci.yml:2175, 2179, 2186, 2190, 2200`; `ci-health.yml:425, 434, 542, 569`), `nasm nasm`
   (`ci.yml:1807`), the missing `apt-get update` (`sanitizers.yml:68`, `fuzz.yml:60`,
   `mutants.yml:208, 341`), and the four stale comments (`ci-health.yml:69`, `cache-hygiene.yml:9`,
   `stale.yml:9-10` — contradicted by `stale.yml:33`).

### Sequencing invariants (the only ordering that matters)

1. PR 3 → PR 4 (composite before its consumers).
2. PR 5 commit 1 → PR 5 commit 2 (clean before gate).
3. PR 1 must not touch `ci-health.yml`'s decision logic (protects three trackers on one contract).
4. PR 2's provenance change alters which lineages are accepted, so it needs its own synthetic-repo
test — never a shared PR with the idempotency change unless the reviewer can see both.
5. Nothing here changes the `visible-red` contract: adding `continue-on-error` to `feature-matrix`
would contradict `scripts/test_ci_gate_structure.sh:209` and is explicitly **not** planned.

---

## 10. Limits of this verification

- **No live GitHub API, no tag history.** The clone carries no local tags for the `v7.x`…`v9.x`
  era, so every statement about what those tags *contain* (H-04's `E0463` loop, SHA→tag mapping) is
  inference, marked as such. Verdicts here are static and reproducible; they are not claims about
  what CI has actually done.
- **Subagent path guard.** The explorers could not read the worktree (`host policy blocked the
  path`); they verified against `/home/xavi/Projects/Rust/webfang` at `main` = `3ab24a31`, which
  this session had created from that very commit with a clean tree. The byte-identity therefore
  rests on Git, not on a second observation.
- **This worktree's `.envrc` was created by the repository owner after the verification**, so no
  cargo build, `ci_fast_gate.sh` lane or mutation harness was run by this session (the host safety
  policy blocks reading and writing `.envrc`, and the pre-commit `identity-gate.sh` denies commits
  in its absence). That is why §4 reports actionlint/zizmor/shellcheck and the two structural
  self-tests — and *no* build result produced here.
- **Parsing detail worth recording:** `wt_envrc_target` (`scripts/lib/worktree_paths.sh:57`) and
  `scripts/check_target_isolation.sh:207` only accept `^[[:space:]]*export[[:space:]]+CARGO_TARGET_DIR=`.
  A five-line `.envrc` without the `export` prefix reads as *no declaration at all*, and the
  pre-commit gate denies with `no CARGO_TARGET_DIR declaration in this tree's .envrc`.
- **Reproduce:**

```bash
actionlint -no-color .github/workflows/*.yml    # note: -color=never is rejected by 1.7.12
zizmor --offline --format=plain .github/workflows/
shellcheck -x scripts/*.sh
bash scripts/test_ci_gate_structure.sh
bash scripts/test_guard_coverage.sh --no-mutation
```
