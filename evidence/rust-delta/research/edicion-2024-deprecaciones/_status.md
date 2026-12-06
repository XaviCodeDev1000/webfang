# _status — tema `edicion-2024-deprecaciones`

Fase 1 (investigación) — **completa**.
Ventana recorrida: 1.81 → 1.100 (20/20 archivos de `_raw/versions/` leídos o filtrados).
Fichas totales: **83**. Guía consolidada: `_ed2024-guia-migracion.md`.

## Estado por versión

| versión | estado | fichas | nota |
|---|---|---|---|
| 1.81 | con fichas | 4 | `#[expect]` (RFC 2383), renombre `PanicInfo`→`PanicHookInfo`, deprecación de `-Cinline-threshold` |
| 1.82 | con fichas | 3 | `unsafe extern` (precondición de 2024), `&raw const/mut`, `+ use<'lt>` |
| 1.83 | con fichas | 4 | `expr_2021` (escape hatch de 2024), hard error de `cfg_attr`+`crate_type`, `#[expect(missing_docs)]` |
| 1.84 | sin novedades | 0 | — |
| 1.85 | **con fichas** | **14** | **Edition 2024 estable: el paquete completo, una ficha por cambio** |
| 1.86 | con fichas | 4 | `missing_abi` warn, `cenum_impl_drop_cast` error, atributos no-op eliminados, libtest/`cargo login` |
| 1.87 | con fichas | 2 | `env::home_dir` **des**-deprecado, endurecimiento de casts/ABI |
| 1.88 | con fichas | 3 | `let_chains` solo en 2024, `--nocapture` deprecado, `#[bench]` de-estabilizado |
| 1.89 | con fichas | 4 | cambio de selección de targets de `cargo fix` (**crítico para el checklist**), `mismatched_lifetime_syntaxes`, `missing_fragment_specifier`, intrínsecos eliminados |
| 1.90 | sin novedades | 0 | — |
| 1.91 | con fichas | 6 | `semicolon_in_expressions_from_macros` deny, lints de deprecación deny, temporales de `pin!`/`format_args!` en `if let` (2024), orden de drop de bindings, FCW de temporales 1.92, endurecimiento sintáctico |
| 1.92 | con fichas | 3 | lints del never type deny, extensión de temporales en `pin!`, `invalid_macro_export_arguments` |
| 1.93 | con fichas | 3 | `deref_nullptr` deny, `#[test]` en posición inválida, FCW de `...`/`repr(C)` |
| 1.94 | con fichas | 4 | macros de std por prelude (no `#[macro_use]`), captura de closures, `dead_code` heredado, `unused_visibilities` |
| 1.95 | con fichas | 4 | `Eq::assert_receiver_is_total_eq` deprecado, `mut ref` re-gateado (Match Ergonomics 2024), rustdoc y deprecaciones, `ambiguous_glob_imported_traits` |
| 1.96 | con fichas | 4 | `reexport_test_harness_main` re-gateado, precedencia de `export_name`, `-Csoft-float` eliminado, `{self as name}` |
| 1.97 | con fichas | 6 | deprecación de `std::char`, `f64` deprecados eliminados, v0 mangling, `pin!` sin coerción deref, FCW de `From<{float}>`, shorthands de índice |
| 1.98 | con fichas | 4 | lints de símbolos de runtime, `c_void_returns`, `ambiguous_glob_imports` error, `repr(transparent)` |
| 1.99 | con fichas | 5 | módulos integrales legacy deprecados, `semicolon_...non_local_macros`, resolver/`default-features` en 2024, `no_mangle_generic_items`, patrones `let` |
| 1.100 | con fichas | 6 | never type + fallback `!` en todas las ediciones, `Infallible` = `!`, `unfulfilled_lint_expectations`, `if let` en closures, `box` patterns, `aligned_fields_in_packed` |

## Verificación empírica realizada (rustc 1.100.0)

Todo con `rustc --edition 2021` vs `--edition 2024` sobre programas mínimos; los mensajes citados en
las fichas son la salida literal. Reproducido:

- `unsafe_op_in_unsafe_fn` (warn en 2024, limpio en 2021)
- `missing_unsafe_on_extern` (`extern blocks must be unsafe`)
- `unsafe_attr_outside_unsafe` (`#[no_mangle]` en 2024)
- `keyword_idents_2024` (`gen`)
- `impl_trait_overcaptures` + fix con `+ use<>` (`E0597` en el call site)
- `static_mut_refs` (warn en 2021 → error en 2024) + fix con `&raw const`
- `rust_2024_incompatible_pat` (`ref` redundante)
- `deprecated_safe_2024` = `std::env::set_var`/`remove_var` (`E0133` en 2024)
- `edition_2024_expr_fragment_specifier` (`const { ... }` y `_` en `expr`)
- `rust_2024_prelude_collisions` (`impl Future` compila en 2024, `E0405` en 2021)
- `boxed_slice_into_iter` (`E0277` por item `&u8` vs `u8`)
- orden de drop de tail expression y de `if let` (binario ejecutado en ambas ediciones)
- `#[expect]` / `unfulfilled_lint_expectations`
- `std::panic::PanicInfo` deprecado; `std::u32::MAX` deprecado; `std::char::is_alphabetic`/`to_lowercase` ya eliminados
- `Eq::assert_receiver_is_total_eq` (FCW `internal_eq_trait_method_impls`)
- `semicolon_in_expressions_from_macros` deny
- resolver 3 implicado por `edition = "2024"` en un workspace virtual (`cargo metadata --no-deps --offline`)
- grupo `rust_2024_compatibility` enumerado con `rustc -W help` (14 lints)

No verificado (marcado en la ficha correspondiente con `confianza: media|baja`):
`rust_2024_guarded_string_incompatible_syntax` con ejemplo propio, el detalle fino de
`ambiguous_glob_imported_traits`, el orden de drop de bindings de 1.91, la extensión de temporales de
`pin!` de 1.92, los cambios de captura de closures de 1.94/1.100 (nota de release explícita, caso
diferencial no reproducido), y cuál es el default real de selección de targets de `cargo fix` en
1.100 (el release note de 1.89 y `cargo fix --help` de 1.100 se contradicen; el checklist pasa
`--all-targets` explícito y no depende de la respuesta).

## Límites respetados

- No se abrió código de webfang (Fase 2).
- `_raw/` no se re-descargó ni se modificó.
- No se tocó `MANIFEST.md` ni `SUMMARY.md`.
- Directorios de scratch fuera del worktree: `/tmp/edprobe` y `/tmp/edres.*` (pruebas de `rustc` y de
  resolver de Cargo). Quedan en el sistema temporal, no en el repositorio.
