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
- S4: "**A differential test is part of the slice**: a provider with no extra fields must produce
  **byte-identical** output to today. Without that test \"additive\" is an assertion, not a fact."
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
