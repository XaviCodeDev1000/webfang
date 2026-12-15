# ci-policy-fixes — close the four accepted A-4z findings

Objective: implement the four findings A-4z recommended (Z10, Z3, Z4, Z9) as small,
independently verifiable CI-policy changes.
Branch: `ci/policy-fixes` (base `origin/main` `729dc7be3`). Delivery: sequential PRs
(no stacked PRs), strategy `ask-on-risk`. Test runner: `bash scripts/ci_fast_gate.sh`
lanes plus the per-task shell harnesses; no Rust source changes, so no nextest.

## Specs

S1 — Z10a, pin the Sanitizers toolchain.
`.github/workflows/sanitizers.yml` currently selects a floating `nightly` in three
places: `RUSTUP_TOOLCHAIN: nightly` (miri), `rustup toolchain install nightly
--component rust-src` (tsan), and `cargo +nightly ...` (miri, tsan, lsan); the
`dtolnay/rust-toolchain` steps pass no `toolchain:` input, so they install the
`rust-toolchain.toml` channel while the run commands ask for a different one.
Requirement: every nightly selection in that file names the same dated pin the rest of
the repository already uses (`nightly-2026-08-27`), and each job installs the exact
toolchain its `cargo` invocation runs. `scripts/check_toolchain_drift.sh` R2 must still
pass (it exempts `nightly*`).
Acceptance: `grep -n 'nightly' .github/workflows/sanitizers.yml` shows no floating
`nightly` toolchain selection; `bash scripts/check_toolchain_drift.sh` exits 0;
`actionlint .github/workflows/sanitizers.yml` is clean.

S2 — Z10b / issue #3657, wire the identity-gate harness.
`scripts/tests/test_identity_gate.sh` is referenced by nothing: no workflow, no
`ci_fast_gate.sh` lane, no pre-commit hook (`check_dead_tests.sh` only walks `.rs`, so
it cannot see it). Requirement: the local gate and CI both execute it, triggered the
way the neighbouring `scripts/tests/*.sh` harnesses are, and
`scripts/ci_fast_gate_coverage.tsv` declares it.
Acceptance: a diff touching the harness or any file it exercises runs the step in
`bash scripts/ci_fast_gate.sh --lane ci`; a step exists in `ci.yml`'s `repo-guards`
job; `bash scripts/test_ci_gate_structure.sh` passes; the coverage report names the
harness.

S3 — Z3, `scripts/**` is CI surface, not code.
`is_code_file` in `scripts/ci_path_classifier.sh` matches `*/tests/*`, so
`scripts/tests/*.sh` sets `code_changed=true` → `run_code_jobs=true` →
`needs_crossplatform=true`, paying Windows (~25 min), macOS (~18 min) and Coverage
(~17 min) for a shell-harness edit. The file's own contract already says
`scripts/**` is CI surface (`ci_only`) and `docs_only` explicitly excludes it.
Requirement: no path under `scripts/` is code; a `scripts/**` diff keeps `ci_only=true`
and does not set `run_code_jobs`. Existing classification for `crates/`,
`tests/`, `benches/`, `examples/`, `fuzz/`, `*.rs`, Cargo files and config files is
unchanged.
Acceptance: `bash scripts/ci_path_classifier_test.sh` pins both directions (a
`scripts/tests/*.sh`-only diff yields `code_changed=false run_code_jobs=false
ci_only=true`; a `crates/.../tests/*.rs` diff still yields `run_code_jobs=true`);
`bash scripts/test_ci_plan.sh` passes.

S4 — Z4, fork PRs get their `type:*` label without weakening anything.
`pr-validation.yml` runs on `pull_request`, so a fork PR's token is read-only, the
`auto-label-type` job's write is refused, `scripts/auto_label_type.sh` logs a
`::notice::` and skips, and the required `Validate PR metadata` check stays red until a
maintainer labels by hand. Requirement: a fork PR receives the derived `type:*` label
automatically, while no workflow that runs pull-request code ever holds a write-scoped
token. Exactly one labeler acts per PR (no duplicate writes for same-repository PRs).
The security invariants are stated at the call site: base checkout only, never the
head; no repository-local action and no PR-controlled code under the write token;
minimal `permissions:`.
Acceptance: `bash scripts/test_auto_label_type.sh` and
`bash scripts/test_auto_label_type_state.sh` pass, with a case pinning the new opt-in
(fork identity + write-capable invocation → label applied) and the unchanged default
(fork identity + `pull_request` invocation → skip, no failure);
`scripts/auto_label_type.sh` still fails loudly on a real write rejection when the
opt-in is absent; actionlint clean.

S5 — Z9, no unbounded `gh pr list`.
Two scripts call `gh pr list` with no `--limit` (`scripts/apply_release_pins.sh`,
`scripts/declare_pending_publication.sh`), so they silently read the API's default 30.
Requirement: both name an explicit `--limit`, and a repository guard fails a future
`gh pr list` without one. The guard must not fire on comments, on `echo`/message text,
or on a `gh pr list` continued across lines.
Acceptance: the guard's harness (`scripts/tests/test_check_gh_pr_list_limit.sh`)
proves: unflagged call → fail; flagged call → pass; continuation with the flag on the
following line → pass; commented/message mention → pass; the guard is wired into
`scripts/githooks/static-guards.sh` and the local gate; both scripts are clean.

S6 — global rules for every task.
English only in every artifact (no new Spanish, including new notices and error
messages); no `unwrap`/`expect` on a lock in production paths; work-unit commits with
tests and docs beside the behaviour; nothing pushed, no PR opened, no label or issue
edited without an explicit user decision.

## Tasks

- T1 — S1. Pin the Sanitizers toolchain. Route: inline. Status: done (S1 checks observed).
- T2 — S2. Wire `test_identity_gate.sh` into gate + CI + coverage. Route: inline. Status: done (S2 checks observed).
- T3 — S3. Classifier: `scripts/**` is not code. Route: inline. Status: done (S3 checks observed).
- T4 — S4. Fork-safe `type:*` labeler. Route: inline. Status: done (S4 checks observed).
- T5 — S5. `--limit` on `gh pr list` + static guard. Route: inline. Status: done (S5 checks observed).

## Log

L1 (user, verbatim): "Los 4 recomendados (Z10, Z3, Z4, Z9)".
The surrounding mandate (read-only A-4z report already delivered; `.github/` and
`scripts/` edits explicitly authorized for these four; sequential delivery; no push,
no PR/issue/label/comment writes, no re-runs; work from `origin/main`; do not run the
full fast gate; delete temporary files) comes from the pre-compaction session summary
and is recorded here as context, not quoted.

L2 — worktree `ci-policy-fixes` created with `scripts/worktree_add.sh` from
`origin/main`, bootstrapped, identity gate + direnv + codegraph/codedb verified.

L3 — evidence for the four tasks collected read-only in this worktree:
`is_code_file` matches `*/tests/*` while the classifier's own header calls `scripts/**`
CI surface; `repo-guards` has no path filter (only its Cargo steps are docs-gated), so
declassifying `scripts/**` loses no shell guard; `ci_plan.rs` shells out to the
classifier (no Rust mirror to fix) and derives `needs_crossplatform` from
`run_code_jobs`; `check_dead_tests.sh` walks only `.rs`, which is why #3657 stayed
invisible; the labeler already checks out `github.event.pull_request.base.sha` with a
write-scoped token and `auto_label_type.sh` skips on fork identity because a
`pull_request` token is read-only — so the opt-in must come from the workflow, not
from the script's identity probe; `check_workflow_concurrency_hygiene.sh` only
constrains `workflow_dispatch` + `cancel-in-progress`, so a new `pull_request_target`
workflow is unconstrained but must declare its own concurrency; no guard bans
`pull_request_target`.

L4 — T1/S1 done. The 2026-12-14 scheduled run (`49355332156`, all three jobs green)
shows why the pin is hygiene and not a repair: the tsan job installed
`1.102.0-nightly (a27f10be2 2026-12-13)` from `rustup toolchain install nightly`, and the
miri job's `dtolnay/rust-toolchain` resolved its absent `toolchain:` input from
`RUSTUP_TOOLCHAIN: nightly` — so each Monday compiled a different compiler and a
sanitizer verdict was a function of the calendar. No run is red today; nothing here
claims the jobs were broken. Change: `nightly-2026-08-27` (the pin ci.yml's Miri lanes
already use) in `RUSTUP_TOOLCHAIN`, both `dtolnay/rust-toolchain` `toolchain:` inputs,
the explicit `rustup toolchain install`, and all three `cargo +nightly` invocations;
miri runs `cargo miri` (no `+`), so its env and install now name the same toolchain.
Observed: `check_toolchain_drift.sh` exit 0 (R2 exempts `nightly*`); `actionlint` on the
file yields the same 7×SC2086 + 1×SC2129 as `HEAD`'s copy (recorded shrink-only debt in
`scripts/actionlint_baseline.txt`: "sanitizers.yml 8"), so zero new findings.

L6 — T2/S2 done. Wiring in three places: a `lane_ci` block triggered by the gate, the
attestation issuer, the post-commit hook, `scripts/worktree_identity.sh` and the harness;
an unconditional `repo-guards` step in `ci.yml`; and the coverage clause on the
`repo-guards` row of `ci_fast_gate_coverage.tsv`. `scripts/test_ci_fast_gate.sh` caught
the missing piece itself — "lane_ci harnesses missing from the B52 fixture stub list:
test_identity_gate.sh" — so its fixture stub list now carries the harness; that
meta-guard is the reason the lane cannot grow an unmodelled harness in silence.
Observed: harness PASS standalone; `test_ci_fast_gate.sh` 104 ok / 0 fail (was 101/3);
`test_ci_gate_structure.sh` 70 assertions PASS; `check_shellcheck_baseline.sh` OK
(16 shellcheck + 18 actionlint, all baselined); `ci_fast_gate.sh` GREEN. Positive
trigger proof, since this commit's own diff does not touch identity files and the step
correctly SKIPs there: touching `scripts/githooks/identity-gate.sh` for one run made the
gate execute `identity gate semantics (offline)` → PASS, and the file was restored
byte-identically (`git diff --stat` empty, no `git checkout`/`stash`).

L7 — T3/S3 done. `is_code_file` now returns 1 for `scripts/*` before the
`*/tests/*` rule (first match wins in `case`), which is what the classifier's own
contract already said (`ci_only` owns `scripts/**`, `docs_only` excludes it). The
harness section 13 pins both directions with `--format github`, the flag that decides
whether the key file carries `code`/`run_code_jobs` or the human `*_changed` names —
without it the lookup returns '' and every assertion fails for the wrong reason
(observed on the first attempt). RED against `git show HEAD:scripts/ci_path_classifier.sh`
via `CI_PATH_CLASSIFIER`: exactly four assertions fail, all the bug itself
(`code=true run_code_jobs=true` for `scripts/tests/test_identity_gate.sh` and a nested
`scripts/tests/nested/deep.sh`); the Rust-direction assertion passes on both, so it pins
rather than reproduces. GREEN: 73 checks. `scripts/test_ci_plan.sh` 76 assertions OK;
`ci_fast_gate.sh` GREEN with `code=false` for a diff that edits the classifier and its
harness. No `scripts/` file is Rust and none is a Cargo manifest, which is the safety
argument for the rule; `repo-guards` carries no path filter (only its Cargo steps are
docs-gated), so no shell guard is silenced by declassifying the surface.

L8 — T4/S4 done. Design: the opt-in lives in the SCRIPT as
`WEBFANG_AUTO_LABEL_WRITE_CAPABLE=1` (exact string; unset/empty/`true` all keep the
fork skip), and the ONLY caller that sets it is the new
`.github/workflows/pr-fork-label.yml` (`pull_request_target`, opened/edited, fork-only
job condition, base-SHA checkout with `persist-credentials: false`, no repository-local
action, `contents: read` + `pull-requests: write`, per-PR concurrency group). Exactly
one effective labeler per PR: same-repo PRs never enter the fork workflow, and
pr-validation.yml's invocation deliberately never sets the opt-in (pinned by harness),
so its fork run stays a skip while the target run writes. A refused write still fails
loudly in `add_label`/`remove_label`. Security invariants are stated in the workflow
header; zizmor's `dangerous-triggers` carries the point-of-use ignore there, mirroring
ci-health.yml. Known race, documented at the call site: validation may briefly report
the missing label on a fork PR before the fork labeler writes it; the resulting
`labeled` event re-runs pr-validation and self-heals. Observed:
`test_auto_label_type.sh` 148 cases PASS (new fork/deleted-fork/opt-in/non-`1`
cases + 13 wiring pins + a rename-the-opt-in mutation that goes red, oracle-blind by
construction); `test_auto_label_type_state.sh` 15/15; actionlint clean on both
workflows; zizmor `--min-severity high` no findings on both (1 ignored =
dangerous-triggers, point-of-use); concurrency-hygiene and local-action-order guards
hold over 20 workflows; `check_shellcheck_baseline.sh` OK;
`test_ci_gate_structure.sh` 70 assertions PASS; `ci_fast_gate.sh` GREEN (32 PASS).
Risk: item 2 (security — a write-scoped token in a pull_request_target workflow;
mitigated by base-only checkout, no local actions, minimal permissions, fork-only
condition, and the harness pinning every one of those as text).

L9 — T5/S5 done. `--limit 100` at both unbounded sites
(`scripts/apply_release_pins.sh`, `scripts/declare_pending_publication.sh`), with the
reason stated at each call site; the declare harness's fake `gh` learned to consume
the flag like real gh. New guard `scripts/check_gh_pr_list_limit.sh` mirrors
`check_nextest_invocation_lint.sh` (join continuations, split per segment, full-token
`--limit`, self-exclusion, fail-closed missing dirs) plus quote-aware stripping:
quoted spans are removed so `err "gh pr list failed"` never fires, while a `$(...)`
body opened inside double quotes is treated as code — stripping it blind was measured
fail-open on the real `rows="$(gh pr list ...)"` shape and is pinned by the harness's
continuation case. A YAML step `- name:` line is a label, not an invocation, and is
ignored (its `run:` lines are not); the guard caught its own CI step names on day one
and that shape is pinned too. Wired in four places: `static-guards.sh` (9 guards),
`ci_fast_gate.sh` `lane_fmt_and_guards` run_guard pair, `ci.yml` repo-guards step pair,
and the coverage TSV clause. Harness
`scripts/tests/test_check_gh_pr_list_limit.sh`: 18 cases PASS, `# NEGATION:` marker
present, and replacing the guard with `exit 0` turns it red (verified manually).
Observed: `test_guard_coverage.sh --no-mutation` OK (39 wired guards);
`test_ci_gate_structure.sh` 70 assertions PASS; `test_ci_fast_gate.sh` 104 ok;
`test_apply_release_pins.sh` 17 ok; `test_declare_pending_publication.sh` 46 ok;
`ci_fast_gate.sh` GREEN, with wiring proven in the CODE lane by a temporary
`lib.rs` comment probe (both steps PASS, file restored byte-identically).
Risk: none (new text guard; the only behaviour change is the explicit window at two
release lookups, whose harnesses pass).
