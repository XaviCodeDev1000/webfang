# PR 3 — composite `setup-rust-env`, unify action pins, Dependabot

Slice 3 of the five-PR CI/CD audit remediation. Issue: #3153 (approved). Parent: #3149.
Branch `ci/setup-rust-env`, base `main` @ `76c15ccb`, worktree `~/Projects/Rust/webfang-worktrees/ci-setup-rust-env`.

## Specs

S1 (composite). "Create `.github/actions/setup-rust-env` carrying the unified pins: `actions/checkout@fbc6f399…`,
`dtolnay/rust-toolchain@6bed0761…`, `Swatinem/rust-cache`, one `taiki-e/install-action` SHA, and
the Linux GTK/OpenSSL/NASM block. Inputs: toolchain, cache key, components, tool list."

S2 (adoption). "Adopt it where this audit already calls for edits: `cross-platform-sandbox.yml` (plus a `paths:`
filter, `cancel-in-progress` on PRs, H-05), `ci.yml:repo-guards`, `ci.yml:coverage`,
`ci.yml:code-quality`."

S3 (pins + dependabot). "`.github/dependabot.yml`, weekly for `github-actions`; then collapse the remaining pins:
**6** `taiki-e/install-action` SHAs (`94c31af3…` ×4, `e88e69ec…` ×7, plus 4 single-use),
**3** `dtolnay/rust-toolchain` SHAs, **2** `actions/checkout` SHAs."

S4 (cache hygiene). "`cache-hygiene.yml` — `gh api --paginate …/actions/caches?per_page=100` (today
`gh cache list --limit 100 --json id,ref`), `concurrency:`, and `permissions:` moved down to
the job (workflow-level `actions: write` is broader than needed)."

S5 (invariant). "PR 4 depends on this one: it consumes the composite instead of adding a fifth copy of the prologue."

S6 (live evidence, verbatim). "PR #3150 — a documentation-only commit — paid for it: `Sandbox smoke (macOS / Seatbelt)` 5m 4s and
`Windows sandbox build checks` 1m 11s, both cold, because the workflow has no `paths:` filter and
never consults the change plan."

## Measured corrections to the issue body (see Log L2-L5)

- S3's "2 `actions/checkout` SHAs" is **already unified**: 60/60 leaves use `fbc6f399…`. Nothing to collapse.
- S3's "3 `dtolnay/rust-toolchain` SHAs" are **not interchangeable**: `02cb101e…` (×3) and `be39649a…` (×3) appear
  where the channel comes from the *ref* (`fuzz.yml`, `sanitizers.yml` pass no `toolchain:`), so a blind swap would
  silently move Miri and cargo-fuzz off nightly.
- S3's taiki SHAs: only `94c31af3…` is a verifiable tag tip (`refs/tags/v2.87.17`); the other five are commits,
  not tag tips. Unify to the verified tag.

## Tasks

| ID | Task | Route | Commit |
|---|---|---|---|
| T1 | Author `.github/actions/setup-rust-env/action.yml` (inputs: toolchain, cache-key, components, tools, linux-deps, checkout) | inline | `ci(actions): add setup-rust-env composite` |
| T2 | Adopt in `ci.yml` `repo-guards` / `code-quality` / `coverage` and in `cross-platform-sandbox.yml` (+ `paths:`, `concurrency:`) | inline | `ci: adopt setup-rust-env in four jobs` |
| T3 | Collapse pins: input-driven `dtolnay` leaves → `02cb101e…`; all `taiki-e/install-action` → `94c31af3…` (tag `v2.87.17`) | inline | `ci: unify action pins` |
| T4 | `.github/dependabot.yml`, weekly, `github-actions` only | inline | `ci: track action pins with Dependabot` |
| T5 | `cache-hygiene.yml`: paged cache sweep, `concurrency:`, permissions down to the job | inline | `ci(cache): page the sweep and scope its token` |

## Log

L1 (user, verbatim): "Listo. Hice el bootstrap en ~/Projects/Rust/webfang-worktrees/ci-setup-rust-env:, megusta tu recomendacion adelante"

L2 (evidence — checkout pins): `grep -rhoE "actions/checkout@[0-9a-f]{40}" .github/workflows/ | sort | uniq -c` → `60 actions/checkout@fbc6f3992d24b796d5a048ff273f7fcc4a7b6c09`. One SHA, 60 leaves. S3 item is a no-op.

L3 (evidence — dtolnay ref semantics): `git ls-remote --heads https://github.com/dtolnay/rust-toolchain` shows the action's refs are **channel branches** (`stable`, `nightly`, `beta`, `miri`, `master`, plus `1.x` version branches). None of the three pinned SHAs is a current branch head. Two of them are used with no `toolchain:` input (`.github/workflows/fuzz.yml:56`, `.github/workflows/sanitizers.yml:26,111`), so there the SHA alone selects the channel; `sanitizers.yml` runs `cargo miri setup` and `-Zsanitizer=leak`, both nightly-only. Unifying those to the input-driven SHA would move them off nightly.

L4 (evidence — taiki refs): `git ls-remote https://github.com/taiki-e/install-action | grep -E "<the six SHAs>"` → only `94c31af3… refs/tags/v2.87.17` matches a ref. The other five are reachable commits, not tag tips. Decision: unify to the one verified tag.

L5 (evidence — prologue duplication): 60 `actions/checkout`, 39 `dtolnay/rust-toolchain`, 15 `taiki-e/install-action`, 15 `Swatinem/rust-cache` leaves across 18 workflow files. No `.github/actions/` and no `.github/dependabot.yml` exist at `76c15ccb`.

L6 (decision): PR 5 owns R3-02 (fail closed when `.github/support.json` is missing, naming the real derivation source). Measured cost of the fatal path in `scripts/test_release_provenance.sh`: PASS=89 FAIL=0 → PASS=83 FAIL=6 (rows I.1, I.2, I.7 lack the inventory). Owner approved fail-closed; it is out of this slice's surface, so it lands in PR 5.

L7 (evidence — the PR's Step 0 ancestry premise is unsound; owner approved the content check as the accepted
proof). `merge-base --is-ancestor` cannot certify a pinned SHA: after
`git clone --bare --filter=blob:none https://github.com/dtolnay/rust-toolchain /tmp/rtc.git`, the loop
`for ref in stable nightly beta; do git -C /tmp/rtc.git merge-base --is-ancestor 6bed0761… refs/heads/$ref; done`
prints `no`, `no`, `no` (rc=1 each) — with both the refs and the commit object present locally, so this is not a
filtered-clone artifact. Cause: the channel branches are synthetic tips. Each release pushes one commit onto the
current `master` tip whose only change is injecting the channel default, orphaning the previous channel commit
(`git log -1 6bed0761` → parent `d103106`, subject `toolchain: stable`; today's `stable` tip `3900882` has the
same parent-shape). So ancestry can only ever certify the CURRENT tip, never a historical pin.

The channel is provable from the commit's own content: `git diff 6bed0761 d103106` → `-required: false`,
`-default: stable`, `+required: true`, i.e. `6bed0761`'s `action.yml` declares `default: stable`; the same test on
`be39649a` yields `default: nightly`, independently confirming L3. Owner confirmation:
`gh api "repos/dtolnay/rust-toolchain/contents/action.yml?ref=<sha>" --jq .content | base64 -d | grep -A1 '^  toolchain:'`.
Consequence: T2's conversions of `6bed0761` are safe on `default: stable`, and T3's "do not unify `be39649a…`"
note rests on `default: nightly`, not on any branch head.

L8 (evidence — a composite action cannot own the checkout). The first push of PR #3187 went red in 4s on
`Repo guards`, 6s on `Sandbox smoke (macOS / Seatbelt)` and 3s on `Windows sandbox build checks`, all with the
same error (run 46412420176, job 141826444405):

    ##[error]Can't find 'action.yml', 'action.yaml' or 'Dockerfile' under
    '/home/runner/work/webfang/webfang/.github/actions/setup-rust-env'.
    Did you forget to run actions/checkout before running your local action?

Cause: the runner resolves a local action's own files BEFORE executing any step, so a composite whose first step
is `actions/checkout` can never provide its own source — the workspace is empty when the action is resolved.
Fix: the composite dropped the checkout step and the `fetch-depth`/`persist-credentials` inputs; every caller
keeps `actions/checkout` as its first step and the composite supplies toolchain + cache + tools. The PR body and
the action's own description now say this, because it is the kind of thing that reads as obvious only after it
fails once.

Follow-up owed (PR 5, hygiene): a static guard that fails when a job uses `./.github/actions/*` before an
`actions/checkout` step. CI caught this in 4 seconds, but only because three jobs adopted the composite in the
same push; the next adopter in an untouched workflow would find out the same way.
