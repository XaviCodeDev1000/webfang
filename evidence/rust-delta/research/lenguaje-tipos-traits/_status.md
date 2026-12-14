# Estado — tema `lenguaje-tipos-traits`

Ventana 1.81 → 1.100 recorrida completa. Un archivo por versión en
`_raw/versions/<version>.md`, una ficha por novedad relevante para el tema.

| versión | estado | fichas | notas |
|---|---|---|---|
| 1.81 | procesada | 6 | lifetimes elididos, tipos opacos, lint de lifetime en consts |
| 1.82 | procesada | 7 | `+ use<'lt>` (captura precisa), patrones de tipos vacíos, supertraits outlives |
| 1.83 | procesada | 9 | refs mutables en `const`, lifetimes raw, `expr_2021`, `dyn` + HRTB |
| 1.84 | procesada | 4 | solver next-gen en coherence, coerciones de `dyn` |
| 1.85 | procesada | 5 | async closures, `AsyncFn*` en prelude, inferencia con `where` mixtos |
| 1.86 | procesada | 2 | upcasting de trait objects, cast de enum con `Drop` |
| 1.87 | procesada | 9 | `use<...>` en RPITIT, `Self: Sized`, tipos asociados de `dyn`, tokens pegados |
| 1.88 | procesada | 5 | `let`-chains (solo Edition 2024), preferencia de impls, defaults const genéricos |
| 1.89 | procesada | 11 | const args inferidos, lint de lifetimes, extensión de temporales, `?Sized` |
| 1.90 | procesada | 2 | consts con refs mutables como valor pero no como patrón |
| 1.91 | procesada | 8 | orden de bindings/drop, `let`-`else` en dropck, `static ||` inválido |
| 1.92 | procesada | 8 | prioridad de bounds, multi-bound de tipo asociado, temporales de `pin!` |
| 1.93 | procesada | 6 | LUB de ítems de función, `const` con refs mutables a `static` |
| 1.94 | procesada | 7 | captura de closures vs patrones, dyn lifetime casting, macros por prelude |
| 1.95 | procesada | 9 | `if let` guards, semántica de pattern matching, `Eq` manual |
| 1.96 | procesada | 8 | never en tuplas, RPITIT privado, `assert_matches!` |
| 1.97 | procesada | 6 | `pin!` sin deref coercion, patrones de struct, fallback de `{float}` |
| 1.98 | procesada | 6 | acortar `&mut` en unsize invariante, `dyn` elidido, `derive(Ord)`. |
| 1.99 | procesada | 9 | never type ajustado, lifetimes de consts asociadas, `#[macro] mod foo;` |
| 1.100 | procesada | 9 | never type estabilizado + fallback, dyn-compatibilidad, captura en `if let` |

Total: 20/20 versiones procesadas, 136 fichas.

## Fuera de alcance de este tema (referencia para el orquestador)

- Edition 2024 y migraciones (`let`-chains es el cruce principal), deprecaciones → `edicion-2024-deprecaciones`.
- `Send`/`Sync`, `Pin`, `Future`/`Waker`, runtime → `async-concurrencia`.
- APIs concretas de stdlib (`assert_matches!`, `core::range`, allocators) → `stdlib-*` / `tooling-*`.
- `unsafe`, lints de soundness y `extern` ABI → `errores-lints-unsafe`.
