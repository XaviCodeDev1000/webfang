# ci(release): pin that release-plz update needs no token (#3234)

Block 3 of the owner mission. Worktree `/home/xavi/Projects/Rust/webfang-worktrees/ci-release-token-free`, branch `ci/release-token-free`, base `origin/main`.

## Specs

**S1.** A check runs `env -u GITHUB_TOKEN -u GH_TOKEN release-plz update` in a scratch clone and asserts `rc=0` with a clean tree, or documents why the property cannot be pinned.

**S2.** The check names the CLI version it was measured with and fails loudly (never silently passes) when the CLI is absent.

**S3.** The "hueco 1" claim is closed with a pointer to that check: 55 of the 56 `release-plz.yml` reds between `2026-11-25` and `2026-12-02` are detectable without a token by `release-plz update` itself, which fails with `cannot find package "webfang_sandbox_wrapper" in workspace` on the pre-`f0456da2` tree.

## Tasks

| ID | Spec | Commit |
| --- | --- | --- |
| T1 | S1, S2 | scripts/check_release_plz_token_free_update.sh + repo-guards step under the same `docs_only != 'true'` condition as its siblings |
| T2 | S1, S2 | scripts/tests/test_check_release_plz_token_free_update.sh with stub-CLI shapes |
| T3 | S3 | the guard's header states the measurement and the version |

## Log

**L1.** Owner order, verbatim: «**#3234.** Pega la tabla de rojos del 25-nov al 1-dic: cada `Release-plz PR` fallido con su primera línea de error, clasificado como detectable o no por `release-plz update` sin token. Si al menos un rojo es detectable, haz el PR (`ci(release):`) según mis reglas anteriores. Es un paso en `repo-guards` con productor y consumidor bajo la misma condición, con regresión que falle antes y pase después, sin tocar `release.yml`, y va solo en cola.»

**L2.** Measured: 56 reds in that window. 55 first-error lines are `1: cannot find package "webfang_sandbox_wrapper" in workspace "..."`, 1 is `Token revoked` (`46710124278`, `2026-12-01T18:03:51.4962377Z`, a post-step cleanup message after the real failure). Detectable by the CLI without a token: the 55. Proof: on a clone at `f0456da2^` with tag `v9.2.4` and no token, `release-plz update` exits 1 with exactly that cause; on `origin/main` (`23abe0f9`) the same command exits 0.

**L3.** Decision: option A. The composite `./.github/actions/setup-rust-env` in
`repo-guards` now receives `tools: release-plz@0.3.169` — one input line, through the
composite's already-pinned `taiki-e/install-action` (`TOOLS.md:97` lists release-plz as a
supported tool). Without it the guard would `FAIL: release-plz is required but absent` on every
non-docs-only PR, which is the failure S2 exists to expose, so the prerequisite belongs in the
same commit as the guard.

**L4.** Bug found while wiring, documented because it is the reason the guard has two shapes: a
CI checkout is a detached HEAD with no local branches, so a clone of it mirrors no branch and
`release-plz update` dies with `cannot determine current branch` before reaching the property.
The guard checks the base out as a branch tracking a remote-tracking ref and re-fetches
`+refs/remotes/*:refs/remotes/*` from the source when the clone carries none.
