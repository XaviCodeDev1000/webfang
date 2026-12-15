# 3570 — cli-hardening-tests: survivor queue, links and pinned exit codes

Epic #3570 (`status:approved`): three phases, one PR each, merged in order 1 → 2 → 3.
Phase 1 hardens `SurvivorTrackingQueue` without changing output; phase 2 resolves the
canonical-vs-raw comparison in link extraction; phase 3 makes the exit-code pin fail
closed and corrects the CLI reference. The summary fields `query_collapse_survivor` /
`query_duplicates_rejected` stay untouched for #3336 (`mcp-obs-ai-arch`); `test-determinism`
explicitly does not apply.

## Specs

**S1** — "Extraer un único predicado compartido de query-collapse (Drop + query presente + raw != canonical) usable por el decorador y por la cola, y corregir el doc que afirma «reused»"
Criterios: "el criterio existe una sola vez (dominio o decisión expuesta por la cola); `survivor_queue.rs` y `url_queue.rs::report_duplicate` consumen la misma fuente; el doc describe el mecanismo real. Sin cambio en `query_collapse_survivor`/`query_duplicates_rejected` ni en links emitidos."

**S2** — "Test de acuerdo entre el camino del decorador y el de la frontier: si discrepan, el test falla"
Criterios: "fixture de URLs con query bajo `Drop` ejercita ambos caminos y afirma la misma decisión survivor/duplicada; el test nombra la propiedad (no un conteo casual)."

**S3** — "Señal estructurada ante recuperación de poison en el decorador (`survivor_of` y `record`), con test o rationale explícito"
Criterios: "la recuperación `PoisonError::into_inner()` emite evento de tracing con campos (nunca fatal, nunca silenciosa, regla del repo); hay test que la observa o rationale registrado de por qué no puede observarse."

**S4** — "Decidir y pinear la semántica de «primer survivor» entre keys en carrera: determinista o documentada como no determinista"
Criterios: "decisión registrada; el pin se ejerce con un mecanismo determinista de interleaving controlado (barrera/rendezvous o puntos de yield forzados que ordenan la llegada de las keys en carrera), con cero sleeps y cero carrera real al azar —si el pin dependiera de timing real sería flaky o vacuo y no cuenta—; si se hace determinista, sin cambiar los campos emitidos."

**S5** — "Quitar el costo del hot path: el `url.clone()` por push y la segunda canonicalización por URL rechazada con `Drop`"
Criterios: "sin clone por push ni `dedup_key` recomputado para el rechazado, reutilizando lo ya calculado en la decisión de duplicado; salida idéntica (campos y links) probada por la suite existente sin modificar expectativas."

**S6** — "Decidir e implementar la comparación en `extract_links_with_policy`: canonical-vs-canonical, o remover/renombrar el chequeo `contains()` para que código y comentario describan lo mismo (R-16)"
Criterios: "el comentario deja de admitir un mismatch vivo: o compara keys canónicas contra keys canónicas, o la operación se llama lo que realmente hace; cualquier cambio en links emitidos se anuncia en el PR como cambio de comportamiento (R-18; única fase de #3539 autorizada a cambiarlos, con el anuncio explícito en el cuerpo del PR, no solo en commits); la garantía sobre los campos del summary de la Fase 1 sigue aplicando (`query_collapse_survivor`/`query_duplicates_rejected` no cambian)."

**S7** — "Tests en ambas políticas `DedupQueryPolicy`, incluido caso de URL paginada (R-17)"
Criterios: "tabla keep/drop × {normal, paginada con query} pineando links emitidos resultantes de la decisión anterior; snapshots `insta` obligatorios de los links emitidos por política (salida observable: se agregan/actualizan en esta fase y se revisan, sin condicional)."

**S8** — "Derivar el conjunto esperado de códigos desde las constantes `EXIT_*` de `cli/error.rs` (o fallar ante cualquier constante no listada), con dos alcances separados y no sustituibles"
Criterios, alcance (i): "el test parsea todas las tablas declaradas de `docs/error-classification-matrix.md`, no solo las Family/Typed-overrides de hoy (problema 2 del body)"; alcance (ii): "el test audita además `docs/src/cli-reference.md` como documento propio contra las constantes (problema 3). Parsear solo la tabla nueva del cli-reference no da por cumplido el alcance (i), ni cubrir la matriz sola da por cumplido el (ii): hacen falta ambos. Desaparece la lista hardcodeada `KNOWN` como verdad; agregar una constante `EXIT_*` nueva sin documentarla hace fallar el test automáticamente en el/los documento(s) que corresponda(n)."

**S9** — "Negative control que demuestra el fallo ante una constante indocumentada, sin mutar constantes de producción"
Criterios: "el control se ejerce sobre la comparación como función pura/helper que recibe el conjunto derivado y el conjunto documentado como entradas: el test le pasa en memoria un código sintético indocumentado y afirma que la aserción de matriz falla nombrando ese código; jamás se agrega, renombra ni muta una constante `EXIT_*` de producción para montar el control. El camino positivo (constantes reales documentadas) sigue verde en el mismo test."

**S10** — "Corregir `docs/src/cli-reference.md`: filas para `EXIT_SSRF_BLOCKED` (70) y `EXIT_WAF_BLOCKED` (71), y sacar SSRF del 69 (`EXIT_UNAVAILABLE`)"
Criterios: "la tabla del cli-reference coincide 1:1 con las constantes (`EXIT_UNAVAILABLE`=69, `EXIT_SSRF_BLOCKED`=70, `EXIT_WAF_BLOCKED`=71) y el test de arriba la cubre en su alcance (ii); grep de verificación sin filas SSRF-en-69 contradictorias."

Epic invariants binding on every phase: "ninguna fase supera ~400 líneas de diff"; "`cli_harness`/`BehavioralTest` (E2E con wiremock + TempDir) **no aplican** a estos pins"; "Toda salida observable lleva snapshots `insta` obligatorios"; PR trailers — phase 1 `Closes part of #3539`, phase 2 `Closes #3539`, phase 3 closes #3543.

## Tasks

| # | Spec | Phase | What | Route | Commit |
|---|---|---|---|---|---|
| T1.1 | S1 | 1 | Shared query-collapse predicate (domain home) + both consumers + fix the "reused" doc | worker A, worktree `refactor-harden-survivor-queue` | phase-1 slice |
| T1.2 | S2 | 1 | Decorator-vs-frontier agreement test naming the property | worker A, same | phase-1 slice |
| T1.3 | S3 | 1 | Poison-recovery tracing signal in `survivor_of`/`record` + test observing it | worker A, same | phase-1 slice |
| T1.4 | S4 | 1 | First-survivor decision D1 + controlled-interleaving pin (zero sleeps) | worker A, same | phase-1 slice |
| T1.5 | S5 | 1 | Remove per-push clone and second canonicalization | worker A, same | phase-1 slice |
| T2.1 | S6 | 2 | `extract_links_with_policy` comparison decision D2 + honest implementation | worker, worktree off merged phase 1 | phase-2 slice |
| T2.2 | S7 | 2 | Both-policy tests + paginated case + `insta` snapshots of emitted links | worker, same | phase-2 slice |
| T3.1 | S8 | 3 | Fail-closed derivation from `EXIT_*` constants, both scopes | worker B, worktree `test-pin-exit-codes` | phase-3 slice |
| T3.2 | S9 | 3 | In-memory negative control (pure comparison helper) | worker B, same | phase-3 slice |
| T3.3 | S10 | 3 | `after_help` rows 70/71 + SSRF off 69 + regenerate doc + extend `ALL_EXIT_CODES` | worker B, same | phase-3 slice |

## Log

- **L1** (owner request, verbatim): "vamos a analizar en profundidad y planificar la implementaciones de las fases de la issue #3570 con odd y ejecutar rdd en cada fase, tu eres el orquestrador y delegas maximo dos agentes workers para ejecutar y tu controlar"
- **L2** (owner decision): merge policy — the orchestrator merges each phase with `scripts/merge-when-green.sh <PR> --queue` once the phase is green in CI and its native review is resolved; the human keeps the review switch and consent decisions.
- **L3** (decision D1, first-survivor semantics): documented NON-deterministic (first rejection-completion wins) + deterministic controlled-interleaving pin. Evidence: `record` runs after the inner `push_prioritized` await returns `false`, so the winner is the first lock-holder with an empty slot in rejection-completion order — making it deterministic (e.g. a tie-break key) would change the emitted `query_collapse_survivor` under races, violating "sin cambiar la salida" and the #3336 contract.
- **L4** (decision D2, R-16): honest rename/doc — keep the raw-repeat collapse at extraction, name the operation for what it does; the frontier decides query distinctness. Evidence: canonical-vs-canonical at extraction would collapse query variants before the frontier sees them, so `UrlQueue::report_duplicate` never fires and `query_duplicates_rejected` changes — the epic explicitly forbids changing those fields; memory obs #3862 records that the frontier-level collapse is the authoritative one.
- **L5** (surface constraints found in planning, binding): `infrastructure/crawler/url_queue.rs` measures 501 (baseline entry 881, stale — do NOT grow the file; honest reading keeps it ≤ its current size); `infrastructure/crawler/link_extractor.rs` measures 741 = baseline 741 (do NOT grow — new tests go into a sibling `#[path]`-mounted test module with its snapshots, like `cli/error_matrix_tests.rs`); `cli/error.rs` measures exactly 500 and is NOT grandfathered (must NOT grow — the derivation parses it with `include_str!`); `cli/args/mod.rs` is grandfathered at 797 (the EXIT CODES help rows live in `after_help` there); `docs/src/cli-reference.md` is GENERATED by `scripts/gen-cli-reference.sh` from `webfang --help` (drift gate `--check`); `ALL_EXIT_CODES` in `crates/webfang_core/tests/preflight_diagnostics.rs` omits 70/71 — latent defect to fix inside T3.3.
- **L6** (parallelism): phases 1 and 3 are implemented concurrently in two worktrees with disjoint edit surfaces; PRs are delivered in DoD order 1 → 2 → 3 (phase 2 branches off merged phase 1).
- **L7** (phase 3 delivery, 2026-12-15): T3.1–T3.3 implemented in worktree `test-pin-exit-codes` (branch `test/pin-exit-codes`, base `7a30b75e0`). `error_matrix_tests.rs` (481 lines) derives every `EXIT_*` from `cli/error.rs` via `include_str!` instead of a hand-listed array (#3543), compares it against BOTH table scopes (`docs/error-classification-matrix.md` and `docs/src/cli-reference.md`) with the shared pure `assert_exit_codes_match`, and proves both directions in memory through `catch_unwind` without touching a production constant. RED observed before the doc fix: `cli-reference.md: EXIT_* constant 70 is never named in the document`; GREEN after adding rows 70 (`EXIT_SSRF_BLOCKED`) and 71 (`EXIT_WAF_BLOCKED`) to `after_help` and dropping "SSRF refusal" from row 69. `docs/src/cli-reference.md` regenerated with `scripts/gen-cli-reference.sh` (`--check` clean). `ALL_EXIT_CODES` extended with 70/71 (latent gap: it omitted both, so the help-drift tests never enforced them). Checks: `cargo check --all-features --tests`, the three pin tests, `preflight_diagnostics` + `behavioral` 217/217, clippy strict, fmt, file-size ratchet (481 <= 500), duplication 8096 < 8143.
- **L8** (phase 2 delivery, 2026-12-15): T2.1/T2.2 implemented in worktree `test-links-canonical-raw` (branch `test/links-canonical-raw`, base `dd966c575` = merged phase 1). D2 executed as the HONEST DOC, not canonical-vs-canonical: a prototype seen-set canonical-vs-canonical implementation made `crawl_summary_carries_query_collapse_survivor_at_info` fail (`page=2 must have been rejected as a query duplicate, got 0`) because collapsing variants at extraction drains the frontier's `query_duplicates_rejected` — the epic forbids changing those fields, so the prototype was reverted and the real change keeps the raw-repeat collapse semantics byte-identical while stating exactly what the check does (R-16). Tests live in the sibling `#[path]` module `link_extractor_tests.rs` (the file sits at its 741-line baseline): the raw repeat drops / utm variants collapse onto the first raw spelling under Drop, Keep preserves them, a Keep exact-repeat still drops, and the paginated case (R-17) survives extraction with all three pages. Checks: lib 3524/3524, clippy strict, fmt, file-size ratchet (741 == baseline, no growth), duplication 8134 < 8143.
