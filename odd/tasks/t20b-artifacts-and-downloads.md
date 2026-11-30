# T20b — the repository's own artefact classes, and the six unretried downloads

branch `chore/t20b-artifacts-and-dl` · issues **#3133** (`status:approved`) + **#3119** (`status:approved`) · lane D

The slice closes both issues. They look unrelated and are not: each one is a place where the
repository produces or fetches a derived artefact through a path that cannot fail honestly.

## Specs

Verbatim from #3133, section "What this issue asks".

**S1.** "Point the profile output outside the tree, or into a single ignored directory."

**S2.** "Teach `.gitignore` about `*.profraw` and `lcov.info` regardless — the ignore rule must not
depend on the tool being configured correctly."

**S3.** "Consider a pre-commit guard that fails when an untracked artefact of a known class exists.
Today `git ls-files --others` is used only to widen scope, never to fail."

**S4.** "Keep the fix fail-closed: a run that cannot place its output outside the tree should say
so, not silently write into `crates/`."

Verbatim from #3119, section "What this issue asks".

**S5.** "Retry the tool download in the guards step (`curl --retry 5 --retry-all-errors
--retry-delay 2 --connect-timeout 20`), or fetch it from a cache/mirror that does not depend on one
request."

**S6.** "Make the failure legible: a download failure and a lint finding must not print the same
verdict, or the next operator will debug the wrong artefact."

**S7.** "Audit other gate steps for the same unretried `curl`/`wget` pattern."

**S8 (both issues).** "Fail-closed stays fail-closed: a download that never succeeds must still turn
the step red, just after retries and with a message that says so."

## Facts already established — do not re-derive

Measured on `origin/main` at `b68e67f3`:

- Six unretried downloads. `.github/workflows/ci.yml` line 1047 (actionlint tarball), line 1048
  (actionlint checksums), line 1050 (shellcheck tarball), line 1081 (zizmor tarball);
  `.github/workflows/docs.yml` lines 64 and 150 (mdbook-linkcheck zip). All are bare `curl -fsSL`.
- The correct pattern ALREADY EXISTS in the same file: `.github/workflows/ci.yml:1984`,
  `curl -fsSL --retry 3 -o "$RUNNER_TEMP/obscura.tar.gz"`. Follow its shape.
- `.gitignore` knows `coverage/` and `fuzz/coverage/` only. No `*.profraw`, no `lcov.info`.
- No `LLVM_PROFILE_FILE` exists anywhere in the tree; instrumented binaries write
  `default_<pid>_<n>.profraw` into their CWD, and nextest runs each binary from its package root
  (`crates/webfang_core/`). That is how 427 files landed in `crates/webfang_core/` during T3.
- `CARGO_LLVM_COV_TARGET_DIR` moves artefacts, never the profile output.
- `.github/workflows/ci.yml` writes `lcov.info` at the repository root.

## Decisions the owner made (not open questions)

- **The coverage job MAY be changed** to set `LLVM_PROFILE_FILE`; the lane's "downloads only" limit
  was raised explicitly for this. Every other `.github/` change in this slice stays inside the
  downloads: retries, legibility, and the harness registration below.
- **S3 is accepted**, not deferred: ship the pre-commit guard in this slice.

## Tasks

- **T1** (S1, S4) — set `LLVM_PROFILE_FILE` for the coverage run so profiles are written OUTSIDE the
  tree (or into one ignored directory), and make a run that cannot place its output say so instead
  of writing into `crates/`. Evidence: the variable must reach the instrumented binaries that
  nextest launches from package roots — say where and why in a comment.
- **T2** (S2) — `.gitignore` learns `*.profraw` and `lcov.info`. The rule must hold even if T1 is
  reverted or misconfigured: it is the independent net.
- **T3** (S3) — a pre-commit guard that FAILS when an untracked artefact of a known class exists.
  Wire it in `scripts/githooks/` beside the existing guards and give it a hermetic harness in
  `scripts/tests/`, then register that harness as an explicit `ci.yml` step beside its siblings
  (nothing globs `scripts/tests/test_*.sh`; an unwired harness runs nowhere). The guard must be
  testable in both directions: clean tree passes, an untracked `*.profraw` fails.
- **T4** (S5, S7) — retry all six downloads with the shape at `ci.yml:1984`. Audit the rest of the
  workflows for the same pattern and fix what you find, or say what you found and why it stays.
- **T5** (S6, S8) — a download failure must not read like a lint finding. After retries, the step
  still fails, and the message names the tool and the network.

## Boundaries

- No job reordering, no `needs:` changes, no `if:` changes, no workflow other than `ci.yml` and
  `docs.yml`.
- No YAML duplication of the retry flags into six copies if a shell function per step reads
  better — but do not create a shared action for this; keep it legible in place.
- English only. `actionlint` must pass (the gate runs it on changed workflows).
- Never touch `CHANGELOG.md`.

## Log

- **L1** (user, verbatim): "D5/T20b son #3133 + #3119."
- **L2** — owner authorized the coverage-job env and the pre-commit guard (see "Decisions").
- **L3** — worktree bootstrapped with `scripts/lib/worktree_bootstrap.sh` from the #3125 branch.

- **L4** (T1, measured — corrects one "Facts" bullet): `CARGO_LLVM_COV_TARGET_DIR`
  **does** move the profile output. `cargo llvm-cov show-env` on this tree prints
  `LLVM_PROFILE_FILE=<target dir>/<workspace>-%p-%<N>m.profraw`, and with
  `CARGO_LLVM_COV_TARGET_DIR=/tmp/x` the profile path becomes `/tmp/x/<workspace>-%p-%<N>m.profraw`
  (cargo-llvm-cov 0.9.1 `set_env`, which sets `LLVM_PROFILE_FILE` itself on the child command).
  Consequence for the slice: a hand-set `LLVM_PROFILE_FILE` in the coverage job would be silently
  overwritten (dead config), so T1 moves the *target dir* outside the checkout and leaves the
  variable to the tool that owns it; a fail-closed step validates the placement before the build,
  and a post-run step asserts no `*.profraw` landed in the tree.
- **L5** (T4, S7 audit): the same unretried `curl`/`wget` pattern exists nowhere else in
  `.github/workflows/`. Two neighbour classes were found and deliberately left: the loopback
  health probes (`ci.yml`, `curl -fsS http://127.0.0.1:...` against a locally spawned process — not
  a network fetch, retry flags would be meaningless) and the tool installs that go through
  `taiki-e/install-action`, `cargo install`, `apt-get install` or `mise install` (retry/caching
  owned by that mechanism). One adjacent finding is NOT fixed here because it exceeds the slice:
  the lint step runs `shellcheck ... scripts/*.sh`, so `scripts/githooks/`, `scripts/lib/` and
  `scripts/tests/` are never statically linted in CI (the local fast gate does lint *changed*
  scripts); widening the glob would surface pre-existing debt across those directories.
