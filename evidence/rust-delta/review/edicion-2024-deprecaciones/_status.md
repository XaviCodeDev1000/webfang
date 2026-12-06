# _status — tema `edicion-2024-deprecaciones` (Fase 2, review)

**Estado: completo.** Veredicto de migración en `_veredicto-migracion.md`.
Insumo: 20 archivos de versión (1.81 → 1.100, 83 fichas) + `_ed2024-guia-migracion.md`.

## Resultado en una línea

**ADOPTAR** `edition = "2024"`. De los 15 cambios del paquete, **2 afectan a webfang hoy**: el #8
(`env::set_var`/`remove_var`, 15 líneas en `crates/webfang_test_utils/src/env_tests.rs`) y el #15
(resolver 3 en un workspace virtual). Esfuerzo **S/M**, riesgo **medio**, MSRV **sin cambios**.

## Disposición por versión

Archivo propio (`<version>.md`) = la versión trae algo que cambia código o una decisión del flip.
"Sin impacto" = verificado con CodeDB, no supuesto.

| versión | fichas | disposición | evidencia del descarte / decisión |
|---|---|---|---|
| 1.81 | 4 | sin impacto en código; **EVALUAR** `#[expect]` como disciplina | `#[expect(` → **1** uso (`crates/webfang_core/src/cli/batch_flow.rs:297`) frente a **160** `#[allow(`. `PanicInfo` → 0 en `crates/` (28 resultados, todos fuera). `-Cinline-threshold` → 0 en `.cargo/config.toml`, `mise.toml`, `rust-toolchain.toml`, `justfile`, CI y `scripts/` |
| 1.82 | 3 | sin impacto; son las **herramientas** del flip | `unsafe extern` → 0 bloques `extern` en `crates/`; `&raw const/mut` → 0 `static mut`; `+ use<>` → 0 usos, disponible como escape del #5 |
| 1.83 | 4 | sin impacto | `expr_2021` → 0 usos (5 `macro_rules!` propias, ninguna con `$e:expr` ambiguo); `cfg_attr` + `crate_type` → 0; `-Csoft-float` → 0 en configs; `#[expect(missing_docs)]` → no se usa |
| 1.84 | 0 | — | sin fichas en el insumo |
| **1.85** | **14** | **`1.85.md` — el paquete completo** | 2 con impacto real, 13 *no-ops* verificados. Detalle cambio por cambio en `_veredicto-migracion.md` |
| 1.86 | 4 | sin impacto | `missing_abi`: hay **0** bloques `extern` que pudieran quedarse sin ABI; `cenum_impl_drop_cast` → 0 enums con `Drop` casteados; `#![no_start]`/`#![crate_id]` → 0; `--logfile`/`cargo login` → tooling sin uso en scripts |
| 1.87 | 2 | sin impacto | `std::env::home_dir` **no** se usa: los 2 sitios usan el crate `dirs` (`crates/webfang_core/src/domain/paths.rs:300`, `crates/webfang_core/src/infrastructure/obsidian/vault_detector.rs:214`); `ptr_cast_add_auto_to_object` → 0 |
| **1.88** | 3 | **`1.88.md` — EVALUAR `let`-chains** | `&& let ` → 0 en `crates/` (imposible en 2021); `--nocapture` → 0 en `scripts/`, `.github/`, `justfile`; `#[bench]` → 0, los 9 targets de `benches/` son `harness = false` + criterion |
| 1.89 | 4 | sin impacto directo; **el cambio de selección de targets es normativo para el plan** | `cargo fix --all-targets` se pasa siempre explícito (la ayuda de 1.100 y la nota de 1.89 se contradicen). `mismatched_lifetime_syntaxes` ya está `warn` en 1.100: si disparara, el gate `-D warnings` estaría rojo, y está verde. `missing_fragment_specifier` → las 5 macros propias usan especificador. `std::intrinsics` → 0 |
| 1.90 | 0 | — | sin fichas en el insumo |
| **1.91** | 6 | **`1.91.md` — IGNORAR en código** | `pin!` → 0 en `crates/` (todo `Box::pin`); `format_args!` en scrutinee de `if let` → 0; `acquire_semaphore!` expande sin `;` final (36 invocaciones en posición de expresión); lints de deprecación en dependencias = riesgo de ecosistema, no del árbol |
| 1.92 | 3 | sin impacto | never-type lints: el fallback ya es `!` en **todas** las ediciones desde 1.100 → neutro al flip; temporales de `pin!`/formato → 0 `pin!`; `#[macro_export]` inválido → 0 |
| 1.93 | 3 | sin impacto | `deref_nullptr` → 0; `#[test]` en posición inválida → el árbol compila hoy; FCW de `...` y `repr(C)` → 0 usos de varargs sin patrón ni discriminantes fuera de `c_int` |
| 1.94 | 4 | sin impacto | macros de std por prelude: el único `#[macro_use]` es local (`crates/webfang_mcp/src/mcp_server/mod.rs:18`, `pub mod macros`), sin colisión de nombres; `unused_visibilities` en `const _` → 1 `pub const _` y está fuera de `crates/`; captura de closures y `dead_code` heredado → sin caso diferencial |
| 1.95 | 4 | sin impacto | `assert_receiver_is_total_eq` → 0 impls manuales; `mut ref` → 0; `rustdoc` hide-deprecated → tooling. `ambiguous_glob_imported_traits` (FCW) es el único a vigilar: 200+ `use super::*` en módulos de test — si dispara, aparece en el paso 0 |
| 1.96 | 4 | sin impacto | `reexport_test_harness_main` → 0; precedencia de `export_name`/`link_section` → 0 atributos; `-Csoft-float` → 0; `use Struct::{self as X}` → 0 |
| 1.97 | 6 | sin impacto | `std::char` → 0 llamadas por módulo (el único `std::f32::consts` es el módulo `consts`, no un módulo integral deprecado); métodos `f64` ocultos → 0; `pin!` sin coerción de deref → 0 `pin!`; v0 mangling y `From<{float}>` → tooling/FCW, se ven en el paso 0; shorthands de índice → 0 |
| 1.98 | 4 | sin impacto | `invalid_runtime_symbol_definitions`/`c_void_returns` → 0 definiciones propias de símbolos de runtime y 0 retornos `c_void`; `ambiguous_glob_imports` error → mismo riesgo de tests que 1.95, 0 evidencia hoy; `repr(transparent)` → 0 |
| **1.99** | 5 | **`1.99.md` — EVALUAR `default-features` heredado** | `crates/webfang_test_utils/Cargo.toml:17` es el único override heredado del workspace; los módulos integrales legacy no se usan |
| 1.100 | 6 | sin impacto en el flip; una nota de disciplina | never type fallback `!` es **neutro** al migrar (ya activo); `Infallible = !` no toca el árbol; `unfulfilled_lint_expectations` sólo importa por el uso de `#[expect]`; captura de closures en `if let` y patrones `box` → 0 |

## Verificación empírica realizada en esta fase

Todo con `rustc 1.100.0`, en un directorio temporal **fuera** del worktree
(`/tmp/edprobe-rv.DDY9N8`), sin tocar el repositorio:

- **`-W rust_2024_compatibility` funciona en `--edition 2021`**: emite los diagnósticos de 2024
  (`warning[E0133]` de `unsafe_op_in_unsafe_fn`; `cannot explicitly borrow within an
  implicitly-borrowing pattern … this changes meaning in Rust 2024`; `this method call resolves to
  <&Box<[T]> as IntoIterator>::into_iter … will resolve to <Box<[T]> as IntoIterator>::into_iter in
  Rust 2024`). **Este es el hallazgo que habilita el paso 0 del veredicto**: medir la migración sin
  migrar. `rustc -W help` confirma que el grupo contiene exactamente los 14 lints de la guía.
- **`unsafe { env::set_var(..) }` no dispara `unused_unsafe` en 2021 bajo `-D warnings`** (`exit=0`
  con `#![deny(unsafe_code)]` + `#[allow(unsafe_code)]`) → el wrapper de `webfang_test_utils` está
  efectivamente "ya pagado", sin deuda escondida. La misma llamada **sin** el bloque `unsafe` da
  `error[E0133]` en 2024 y compila en 2021 → las 15 líneas de `env_tests.rs` son el único código que
  hoy no compila en 2024.
- **`tail-expr-drop-order` no disparó** sobre el ejemplo canónico de la guía compilado con `-W` en
  2021/1.100 (el caso se reprodujo en ejecución en la fase 1, pero no como diagnóstico). Conclusión
  honesta: **el lint no es red de seguridad** para ese cambio; queda auditoría dirigida.

## Límites respetados

- `AGENTS.md` prohíbe `rg`/`grep`/`cat`/`Read` sobre `.rs`: todo el código se consultó con
  `codedb word|search|callers|read` sobre la raíz absoluta del worktree. `grep` sólo se usó sobre
  `Cargo.toml`, `.github/`, `scripts/`, `benches/`, `mise.toml` y `rust-toolchain.toml`.
- No se escribió fuera de `evidence/rust-delta/review/edicion-2024-deprecaciones/`. El código quedó
  de solo lectura; no se corrió `cargo check`, `clippy`, `fmt` ni `nextest` (ninguno hace falta para
  este veredicto y cualquier `RUSTFLAGS` distinto invalidaría el cache de compilación
  compartido del worktree).
- `MANIFEST.md`, `SUMMARY.md`, `research/` y `_raw/` no se tocaron.
- Los contadores de `evidence/mig-2026-01/` son de otro SHA y **no** se citan como evidencia (ver la
  nota de método del veredicto).

## Archivos producidos

| archivo | contenido |
|---|---|
| `_veredicto-migracion.md` | veredicto global, tabla de los 15 cambios, esfuerzo/riesgos, orden de trabajo en 8 pasos, las 5 deprecaciones que más duelen |
| `1.85.md` | el paquete de Edition 2024, ficha por ficha |
| `1.88.md` | `let`-chains (la ganancia que se desbloquea) |
| `1.91.md` | `pin!`/`format_args!` en `if let`, `semicolon_in_expressions_from_macros`, deprecaciones en dependencias |
| `1.99.md` | `default-features` heredado: el único cambio de Cargo condicionado a la edición |
| `_status.md` | este archivo |

Scratch fuera del worktree: `/tmp/edprobe-rv.DDY9N8` (pruebas de `rustc`). No está en el repositorio
y `git status --short` no lo ve.
