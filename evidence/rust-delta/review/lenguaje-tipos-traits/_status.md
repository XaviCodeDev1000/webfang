# Estado — revisión del tema `lenguaje-tipos-traits`

Fase 2 cerrada. Ventana revisada: **20/20** versiones (1.81 → 1.100).
Insumo: 20 archivos de `research/lenguaje-tipos-traits/` con **136 fichas** (el `_status.md` del
investigador dice 136; el encargo decía 127 — manda el conteo real de las fichas leídas).

## Recuento

| métrica | valor |
|---|---|
| fichas de investigación leídas | 136 |
| con recomendación (bloque propio o absorbida) | 19 |
| **descartadas por `relevancia: baja` y/o sin código afectado** | **117** |
| bloques de recomendación escritos | 19 (18 fichas + 1 hallazgo colateral) |
| ADOPTAR | 1 |
| EVALUAR | 2 (1 ficha + 1 hallazgo colateral) |
| IGNORAR | 16 |

Descartes por versión (fichas → descartadas): 1.81 6→6 · 1.82 7→6 · 1.83 9→8 · 1.84 4→4 ·
1.85 5→3 · 1.86 2→1 · 1.87 9→8 · 1.88 5→4 · 1.89 11→10 · 1.90 2→2 · 1.91 8→7 · 1.92 8→8 ·
1.93 6→6 · 1.94 7→5 · 1.95 9→7 · 1.96 8→7 · 1.97 6→5 · 1.98 6→5 · 1.99 9→9 · 1.100 9→6.

Versiones sin ninguna novedad aplicable (archivo con el texto de plantilla): 1.81, 1.84, 1.90,
1.92, 1.93, 1.99.

## Tabla de veredictos

| versión | novedad | veredicto | esfuerzo | riesgo |
|---|---|---|---|---|
| 1.82 | captura precisa `+ use<'lt>` | IGNORAR | S | bajo |
| 1.83 | fragmento de macro `expr_2021` | IGNORAR | S | bajo |
| 1.85 | closures `async` / `AsyncFn*` | IGNORAR | S | bajo |
| 1.85 | *(colateral)* closure de reintento sin `Arc::clone` + `String` | EVALUAR | S | bajo |
| 1.86 | upcasting de trait objects | IGNORAR | S | bajo |
| 1.87 | `use<…>` en RPIT dentro de traits | IGNORAR | S | bajo |
| 1.88 | `let`-chains (**solo Edition 2024**) | EVALUAR | M | bajo |
| 1.89 | lint `mismatched_lifetime_syntaxes` | IGNORAR | S | bajo |
| 1.91 | orden de *drop* según bindings del patrón | IGNORAR | S | bajo |
| 1.94 | captura precisa de closures frente a patrones | IGNORAR | S | bajo |
| 1.94 | macros de `std` por prelude (no `#[macro_use]`) | IGNORAR | S | bajo |
| 1.95 | **`if let` guards** | **ADOPTAR** | S | bajo |
| 1.95 | FCW `ambiguous_glob_imported_traits` | IGNORAR | S | bajo |
| 1.96 | `assert_matches!` (cruce tooling) | IGNORAR | M | bajo |
| 1.97 | sin *deref coercions* en `pin!` (cruce async) | IGNORAR | S | bajo |
| 1.98 | `derive(Ord)` con `PartialOrd` por *fast path* | IGNORAR | S | bajo |
| 1.100 | never type `!` estabilizado | IGNORAR | S | bajo |
| 1.100 | *never type fallback* = `!` en todas las ediciones | IGNORAR | S | bajo |
| 1.100 | *dyn-compatibility* comprobada en más posiciones | IGNORAR | S | bajo |

## Top 5 (por valor de decisión)

1. **`if let` guards — ADOPTAR (1.95).** Único cambio de código que este tema recomienda ejecutar:
   colapsa `match` anidados en cuatro sitios y es legal en Edition 2021 (verificado con rustc 1.100).
   Sitios: `crates/webfang_core/src/infrastructure/crawler/sitemap_parser/xml_core.rs:138-144`,
   `crates/webfang_core/src/domain/persistence.rs:159-168`,
   `crates/webfang_core/src/cli/crash_points.rs:160-166`,
   `crates/webfang_core/src/cli/config.rs:291-302`. Ficha: `1.95.md`.
2. **`let`-chains — EVALUAR (1.88), no ejecutar acá.** Exige `edition = "2024"`; el payoff está
   inventariado (anidamiento de 3 niveles en `crates/webfang_core/src/extractor/mod.rs:73-81`,
   `:99-107`, `:129-138`) y pertenece a `edicion-2024-deprecaciones`. Ficha: `1.88.md`.
3. **Closure de reintento sin clones — EVALUAR (hallazgo colateral de 1.85).** Quita 1 incremento
   atómico + 1 `String` en heap por intento; **no** requiere `async` closures.
   `crates/webfang_core/src/infrastructure/crawler/sitemap_parser/fetch.rs:163-170` +
   `crates/webfang_core/src/infrastructure/crawler/retry_policy.rs:58-63`. Ficha: `1.85.md`.
4. **Never type `!` — IGNORAR con medición (1.100).** No hay ninguna firma `-> !` ni
   `Result<_, Infallible>` en `src/`; solo 3 posiciones de tipo, todas ajenas o cosméticas:
   `crates/webfang_core/src/infrastructure/persistence/pool.rs:25`,
   `crates/webfang_core/src/application/rate_limiter/jitter/sensitivity.rs:97`,
   `crates/webfang_mcp/src/mcp_server/server.rs:102`. Fichas: `1.100.md`.
5. **Upcasting de trait objects — IGNORAR con medición (1.86).** No hay `dyn Sub` → `dyn Super` que
   convertir: los registros son de una capa (`crates/webfang_core/src/application/pipeline/executor.rs:10`,
   `crates/webfang_core/src/application/export_factory/factory.rs:32`) y el único subtrait del repo
   es un extensor blanket (`crates/webfang_core/src/domain/exporter.rs:231,272`). Ficha: `1.86.md`.

## Cruces con otros temas (no duplicar)

- Edition 2024 / `let`-chains / `expr_2021` / `irrefutable_let_patterns` → `edicion-2024-deprecaciones`.
- `Pin`, `pin!`, `format_args!` sin extensión de temporales, capturas de corrutina → `async-concurrencia`.
- `assert_matches!`, `assert_eq!` con temporales acotados, `#[macro_use]` → `tooling-cargo-clippy-tests`.
- `format_args!()` guardable, iteradores de `std` → `stdlib-iteradores-strings-colecciones`.
- `!`/`Infallible` desde el lado de errores y lints de soundness → `errores-lints-unsafe`.

## Método (para auditar)

- Búsquedas en código **solo** con CodeDB sobre la raíz absoluta del worktree
  (`codedb /home/xavi/Projects/Rust/webfang-worktrees/docs-rust-delta …`), nunca `rg`/`grep`/`cat`
  sobre `.rs`. Cero coincidencias se reporta como evidencia (`IGNORAR`).
- Comprobaciones de lenguaje aisladas (guards en Edition 2021, closure prestatario bajo
  `FnMut() -> Fut`) se hicieron con `rustc 1.100.0` sobre archivos scratch **fuera** del worktree;
  ningún archivo del repo se modificó.
- Contexto ya verificado por otros reviewers (`!`-fallback activo, `edition = "2021"` en
  `Cargo.toml:15`, ausencia de `let`-chains) no se repite como hallazgo propio.
