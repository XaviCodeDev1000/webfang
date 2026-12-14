# deps: bump rmcp and migrate chrono to jiff — round 13 front D

Bump `rmcp` to 3.12.1 with `default-features = false` and migrate `webfang_core` off `chrono` to `jiff`, so `chrono` leaves the dependency graph and `RUSTSEC-2026-0543` becomes removable later.

## Specs

- **S1.** «Hay ruta: `rmcp` con chrono opcional (PR upstream `rmcp#1474`, medido en un probe), más migrar el uso directo de `webfang_core`.»
- **S2.** «Aquí solo se **verifica** que se podrá quitar, en un worktree desechable sin commit ni push.» — the `deny.toml` ignore is NOT removed in this change.
- **S3.** «`cargo tree --workspace --all-features --target all -i chrono -e all`, que debe dar `did not match any packages`; `grep -c 'name = "chrono"' Cargo.lock`, que debe dar 0.»
- **S4.** «`git diff --stat` de los ficheros de pruebas entre el commit 1 y el commit 3 debe ser **vacío**.»
- **S5.** «Si tras subir `rmcp` los bytes de los esquemas o de cualquier salida difieren por razones ajenas a chrono, PARADA con el diff.»
- **S6.** «Antes de abrir el PR, pega `git diff --name-only origin/main...HEAD`. Si toca una ruta D19 (`.github/**`, `scripts/**`, `.config/**`, `release-plz.toml`, `deny.toml`, `rust-toolchain*`, `.cargo/**`), PARADA antes de abrir.»

## Tasks

- **T1** golden tests for every observable output that depends on chrono (fixed instants, expected bytes), must pass on `main` before the migration. Route: inline/worker. Commit: `test(deps): pin every chrono-shaped output before the migration`.
- **T2** bump `rmcp` to 3.12.1 with `default-features = false` and the feature set `server,macros,schemars,transport-streamable-http-server`, plus `Cargo.lock`. Commit: `chore(deps): bump rmcp to 3.12.1 without its default chrono feature`.
- **T3** migrate `webfang_core` from `chrono` to `jiff 1.1.0`; `chrono` must leave `Cargo.lock`. Commit: `refactor(core): migrate chrono to jiff`.

## Log

- **L1.** Owner, round 13: «D — Frente D, ahora con ruta (sub-agente de lectura y un único escritor)». D41 supersedes the D38 PARADA. D42 keeps the `deny.toml` ignore out of this PR. D43 fixes the title to `chore(deps): …`.
- **L2.** Owner ruling, D1 close: the edit surfaces were extended to `benches/export.rs` and `crates/webfang_core/tests/**` (my authoring gap, not the writer's), and S4 is enforced by fixing the CODE, not the test — the far-future `Retry-After` is parsed to `i64` epoch seconds and clamped, so `retry_tests.rs` stays byte-identical.
- **L3.** Owner ruling, S5: `rmcp 3.12.1` answers a version-less JSON-RPC 1.0 body with 400/-32600 where 3.9.0 answered 415, which upstream declares a fix — `*(transport)* answer malformed Streamable HTTP bodies with 400 (#1464)` in the 3.12.0 changelog. The new behaviour is accepted and the single row `crates/webfang_mcp/tests/mcp_transport_contract_test.rs` is re-pinned with that link; S4 is relaxed for that file alone.
