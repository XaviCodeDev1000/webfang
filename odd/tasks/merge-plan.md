# Merge plan — ten open pull requests, one at a time

Branch `feat/remediation-plan` · worktree `~/Projects/Rust/webfang-worktrees/feat-remediation-plan`
· base `origin/main @ 312830e0`. Measured 2026-12-04 evening.

## Measured state (every number names its command and SHA)

| PR | Task | State | Commits | Head SHA | Label that matters |
|---|---|---|---|---|---|
| #3331 | T20 `as_any` coverage | CLEAN, review approved | 1 | `7393584f` | `type:testing` |
| #3332 | E14 FeatureGated | CLEAN, review approved | 1 | `ec16e88c` | `type:bug` |
| #3319 | T2a-2 cookie jar CLI | CLEAN | 5 | `9e5d3630` | `type:bug` |
| #3318 | Retry-After ceiling | CLEAN | 8 | `79689882` | `type:bug` |
| #3316 | G1 unbacked store | CLEAN | 11 | `17ed548a` | `type:bug` |
| #3250 | T5 slice 1 (visibility) | CLEAN — **owner is reviewing it** | 19 | `81174153` | `type:feature` |
| #3214 | T12 host rate limit | CLEAN | 9 | `f7d56211` | `type:feature` |
| #3201 | T17b+T18 wire shape | CLEAN | 19 | `793e39e5` | **`type:breaking-change`** |
| #3188 | T13 crawler robustness | CLEAN | 13 | `7494f791` | `type:bug` |
| #3219 | dependabot | CLEAN | 1 | `80dabecb` | `type:chore` |

Source: `gh pr list --state open --limit 30 --json number,title,headRefName,mergeStateStatus,labels`;
head SHAs from `gh api repos/:owner/:repo/pulls/<n> --jq .head.sha`.

## Why this cannot be batched

Two measured collisions, one per artefact class:

**1. Source code is not disjoint.** `for n in …; do git diff --name-only origin/main...$(sha) | grep -cE '^crates/'`
found 15 overlapping pairs. The hub is #3250 (65 code files, 12 shared with #3214 alone); the second hub is
#3319 (31 files, colliding with #3318, #3316, #3250, #3214 and #3188). The collisions cluster in
`application/crawler/{session.rs, engine/build.rs, checkpoint.rs, crawl_task.rs}` and
`application/crawl_options/mod.rs` — exactly the crawler/options area this plan rewrites. Three PRs
(#3250, #3214, #3201) also all add lines to the same two help snapshots
(`behavioral__help.snap`, `cli_binary_test__test_help_contains_scraper.snap`).

`scripts/ci_pr_overlap.sh` therefore refuses a queue batch: disjoint files is a precondition there and
it is false.

**2. Generated artefacts collide by construction.** Seven PRs touch `docs/test-inventory.json` and five
touch `tools/intra-crate-lint/tests/fixtures/real_tree_sites.txt`. Measured in a throwaway clone
(`/tmp/mp3`): merging #3331 then #3332 then #3318 into `origin/main` was **conflict-free**, and
`python3 scripts/ci_test_inventory.py` regenerated with **zero diff** — the JSON auto-merge is
trustworthy. The golden is not: adding #3319 produced

```
CONFLICTO (contenido): Conflicto de fusión en tools/intra-crate-lint/tests/fixtures/real_tree_sites.txt
```

## The rule that follows

**Sequential delivery, one queue entry at a time, and a regeneration cycle between each pair.**
The golden is a derived artefact whose own contract ("the refresh must land in the SAME commit that
changes the tree") means it is never resolved by hand: it is regenerated from the merged tree.

## Cycle for every merge (mechanical, no exceptions)

After merge N lands and `main` is fast-forward-only synced:

```bash
# in the worktree of PR N+1
git fetch origin && git merge --no-edit origin/main          # never rebase; pushed history is immutable
bash scripts/refresh_real_tree_golden.sh                     # regenerates real_tree_sites.txt from THIS tree
python3 scripts/ci_test_inventory.py                         # rewrites docs/test-inventory.json
bash scripts/check_test_inventory.sh && bash scripts/check_file_size.sh
cargo check --all-features                                   # the refreshed tree must still build
git add -A && git commit -m 'chore(golden): refresh against main after #<N>'
git push
```

Then enqueue that PR alone. A branch whose base is behind `main` will fail at the queue's own merge
step, not in CI, so this cycle is what buys the next entry.

## Order

Rationale: true islands first (they cost nothing), the tangled crawler cluster next one at a time with
a full cycle each, the hub #3250 once the owner releases it, and the breaking change last because it
rewrites the help surface the others extend.

1. **#3331** — 8 files, all tests, collides with none. The cheapest possible first entry and a clean
   proof of the cycle.
2. **#3332** — 7 files, MCP only, collides with none. Measured clean after #3331.
3. **#3318** — Retry-After. Touches `wreq_downloader` and `Cargo.toml`, so it collides with #3319 and
   #3316; taking it before them keeps both of those facing one update cycle, not two.
4. **#3316** — G1. Deletes the grandfathered `checkpoint.rs` entry from
   `scripts/quality-baselines.json` (measured: the diff is a one-line removal, and the file that entry
   named was split, so this repays the ratchet rather than widening it).
5. **#3214** — T12. Its 12 shared files are all with #3250, so it must be either side of that merge;
   before is fine and reduces what #3250 has to absorb.
6. **#3188** — T13. Collides with #3316/#3319/#3250/#3214, all of which will already be merged.
7. **#3319** — T2a-2, the second hub (31 files). Taking it last of the crawler cluster means it absorbs
   the whole cluster at once instead of twice.
8. **#3250** — T5 slice 1, 3280/1513 lines, the hub. The owner is reviewing it and will merge it
   himself; the position matters only in that everything before it is already absorbed.
9. **T5 policy half** — local branch `feat/t5-policy-half` (`8ef6c7af`, rebased onto #3250's
   `fd9d4933` with `origin/main` already merged forward, green). It can only open **after** #3250 is in
   `main`. When the owner says so: push the branch after a fresh merge-forward, then open.
10. **#3201** — the only `type:breaking-change`, 19 commits. `feat(cli)!` already sits in the PR title,
    which survives the squash (19 commits > 2), so the marker lands on the surface the queue keeps.

## Out of this plan until the owner decides

- **#3201 fires a release.** Merging it lets release-plz cut a MAJOR. Earlier instruction was "do not
  touch CI/CD/releases"; this is a release act, not a merge act, and it needs an explicit go.
- **#3219 (dependabot).** Untouched by prior instruction. It carries no code-file collision, so it can
  slot anywhere, including now.
- **CI steps the slices recommend but do not carry:** a `cargo nextest run -p webfang_mcp --tests`
  step *without* `--all-features` (the S3 suite is `#![cfg(not(feature = "chromium"))]` and compiles to
  zero tests under CI's `--all-features` at `ci.yml:1858`), and a Rust-level pin for the `M3` survivor
  in `obscura_downloader/mod.rs` (covered today only by CI shell greps).

## What each merge will cost

Measured per entry, not estimated: one merge-forward conflict at most (the golden), one regeneration of
two files, one `cargo check --all-features`. The full local gate `bash scripts/ci_fast_gate.sh` belongs
to whoever merges, since #3323's finding (the local gate not running `ci_test_inventory`) was contradicted
by the measured `scripts/ci_fast_gate.sh` invocations in this tree — that issue needs re-measuring
before it is believed.

## Log

**L1** — Owner instruction, 2026-12-04, verbatim: "ahora revisaa las pr's abertas y creame un plan para
mergearlas todas porque la mayoria son de nuestro plan".

**L2** — The owner is reviewing #3250 himself ("estoy haciendo review a la 3250 cuando termino la
mergeo y te aviso"). That PR is the hub and the largest; everything above is written so it can land
whenever he releases it.