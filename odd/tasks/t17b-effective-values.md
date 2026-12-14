# T17b — show/doctor report the effective provider wire values by name

Complaint: the run applies five wire selectors and no command prints them, and the completion
provider is absent from every diagnostic surface. Branch `feat/t17b-effective-values` from
`a68700c4` (the #3129 head, because the two slices share `cli/commands/show.rs`; sequential
delivery, no stacked PR). Issue #3173 is the approved spec.

## Specs

Verbatim from #3173 (owner-approved body):

- S1: "**`show`: a completion-provider block and a wire-shape section.** Same shape as the existing
  provider block (id, display name, kind, redacted base URL, capabilities, model,
  `allow_loopback`, network policy) plus the five selectors with their **effective** values — the
  value after flag/env/file precedence, not the file text."
- S2: "**`doctor`: the same set** in its own severity style, so the two surfaces cannot disagree."
- S3: "Report **effective values by name**, never secret values. … no API key, no bearer token, no
  credential-bearing URL, and the base-URL redaction stays exactly as it is."
- S4 (AMENDED by owner decision, 2026-11-29 — the original text demanded byte-identical output for
  a config that now legitimately gains the completion block, which contradicted S1):
  "**A differential test is part of the slice**: every line the pre-slice binary printed must still
  appear, byte for byte, and a provider that declares none of the five selectors gains no
  wire-shape line. The new completion-provider block is the one intended addition and is pinned by
  its own snapshot."
- S5 (non-goals, verbatim): "Changing what is sent on the wire. This slice only reports." ·
  "Printing any secret, or un-redacting a base URL." · "#3074 AC7 (live NVIDIA acceptance — needs
  the owner's credential)." · "New `ProviderKind`s, presets, dependencies."
- S6 (verification, verbatim): "Snapshots (`insta`) for the new sections, one per surface, driving
  the real binary through the shared harness; plus the byte-identical differential above as a
  behavioral test; plus `cargo fmt --check`, clippy `--all-targets --all-features -D warnings`, and
  `bash scripts/ci_fast_gate.sh` with its coverage report read."

## Tasks

- T1 (S1, S3, S6): `show` — completion-provider block plus the wire-shape section naming
  `extra_body`, `query_extra_body`, `encoding_format`, `response_format_mode`,
  `max_tokens_parameter` with their effective values; snapshots through the real binary.
  Route: worker (context backstop). Commit: `feat(cli): show names the completion wire shape`.
- T2 (S2, S4, S6): `doctor` — the same values in its own severity style, plus the differential test
  (a provider with no extra fields produces byte-identical output to today).
  Route: worker, same session (depends on T1's vocabulary).
  Commit: `feat(cli): doctor agrees with show about the effective wire values`.

## Log

- L1 (2026-11-29, verbatim): "ok arranca con C2 (T17b) sobre show/doctor, el arreglo de fix(deps) lo
  dejamos para despues porque tengo varios agentes ejecutandose y no quiero duplicar el trabajo, si
  no lo soluciona otro agente al final abripmos la pr"
- L2 (bootstrap): worktree `feat-t17b-effective-values` from `a68700c4`; `.envrc` written by the
  owner (the Pi guard blocks `.envrc` access for the agent — 5 lines, literal tree name, `export`
  on the target line); `direnv allow` applied and activation verified by
  `direnv export bash` → `CARGO_TARGET_DIR=/home/xavi/.cache/cargo-target/feat-t17b-effective-values`;
  identity manifest written; `identity-gate.sh` rc=0; `codedb` 2309 files @ `a68700c49aca`;
  `codegraph init` done.
- L3 (measured for the issue, `codedb` on `a68700c4`): the five selectors have 49/18/11/16/14 hits
  in `crates/` and **zero** in `cli/commands/{show,doctor,blocks}.rs`; the only CLI surface that
  touches them is `cli/commands/connect.rs:82-88`.
- L4 (owner decision, 2026-11-29): S1 wins over S4's literal wording. `show` and `doctor` print the
  completion-provider block **whenever a completion provider exists**, not only when it declares one
  of the five selectors; gating it left the reported gap open for the archetypal config. S4 is
  amended to what it was defending: every pre-slice line survives byte for byte, and a provider
  declaring no selector gains **no wire-shape line**. The new completion block is the single
  intended addition and carries its own snapshot. A comment on #3173 records the same amendment.
- L5 (rounds 3-4, delivery state): `doctor` now reports the completion provider too (same source of
  truth and same block body as `show`, section printed last so the embeddings verdict keeps reading
  as one diagnosis; no credential verdict for a slot doctor never probes — recorded as debt). The
  pre-slice goldens moved to `tests/fixtures/pre_slice_output/*.txt` + `include_str!` and the
  fixtures/harness were rewritten, because the new target pushed the jscpd ratchet to 8289 over
  the 8212 baseline; it now sits exactly at 8212 with 35 tests before and after and **no snapshot
  re-accepted**, which is what proves the rewrite is output-identical. The `intra-crate-lint`
  real-tree golden was refreshed with its generator (the tool's contract wants it in the source
  commit; `2d69715e` was already pushed, so it lands in `588885f5` and the message says so).
  Commits `2d69715e` (feat) and `588885f5` (test), branch pushed. `bash scripts/ci_fast_gate.sh
  --base-ref origin/main` → `PASS=48 FAIL=0 SKIP=2`, rc=0. `#3173` carries `status:approved`; the
  PR waits only on the merge of #3168 (no stacked PRs). Known headroom risk: the ratchet is at
  baseline, so the next duplicated line anywhere in `crates/` fails the gate.
