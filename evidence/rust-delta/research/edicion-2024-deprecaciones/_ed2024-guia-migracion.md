# Guía de migración 2021 → 2024 (Edition 2024)

Documento de entrada para el veredicto de mayor impacto de la misión "Rust Delta".
Todo lo que aparece acá está verificado contra `rustc 1.100.0` / `cargo 1.100.0` en esta
toolchain, salvo lo marcado `[sin verificar]`.

Contexto del proyecto (dato duro, no re-verificado): `edition = "2021"`, `rust-version = "1.100"`.
1.100 >= 1.85, así que **la edición está disponible sin subir MSRV**.

## 0. Cómo se comprobó

- El alcance del paquete no se copió de un blog: se enumeró el grupo de lints con `rustc -W help`.
  En 1.100 el grupo `rust_2024_compatibility` contiene exactamente estos 14 lints:
  `keyword_idents_2024`, `edition_2024_expr_fragment_specifier`, `if_let_rescope`,
  `impl_trait_overcaptures`, `boxed_slice_into_iter`, `static_mut_refs`, `deprecated_safe_2024`,
  `missing_unsafe_on_extern`, `rust_2024_guarded_string_incompatible_syntax`,
  `rust_2024_incompatible_pat`, `rust_2024_prelude_collisions`, `tail_expr_drop_order`,
  `unsafe_attr_outside_unsafe`, `unsafe_op_in_unsafe_fn`.
- Cada fila de la tabla se reprodujo compilando el mismo programa con `--edition 2021` y
  `--edition 2024`; los mensajes citados son la salida literal del compilador.
- Los dos cambios de **orden de drop** se comprobaron ejecutando el binario en ambas ediciones y
  comparando la salida (no son errores de compilación).
- Fuentes primarias: `doc.rust-lang.org/edition-guide/rust-2024/` (una URL por cambio),
  `rust-lang/rust/RELEASES.md` (`_raw/versions/1.85.md`) y el blog de 1.85.

## 1. Tabla maestra (cambio · síntoma en compilación · fix)

| # | Cambio (lint) | Síntoma exacto al compilar en 2024 | Fix |
|---|---|---|---|
| 1 | `unsafe_op_in_unsafe_fn` | `warning[E0133]: dereference of raw pointer is unsafe and requires unsafe block` + nota "an unsafe function restricts its caller, but its body is safe by default" | envolver cada operación insegura en `unsafe { }` dentro del `unsafe fn` |
| 2 | `missing_unsafe_on_extern` | `error: extern blocks must be unsafe` + `help: needs unsafe before the extern keyword` | `unsafe extern "C" { ... }` |
| 3 | `unsafe_attr_outside_unsafe` | `error: unsafe attribute used without unsafe` + `help: wrap the attribute in unsafe(...)` | `#[unsafe(no_mangle)]`, `#[unsafe(export_name = "..")]`, `#[unsafe(link_section = "..")]` |
| 4 | `keyword_idents_2024` | `error: expected identifier, found reserved keyword gen` | renombrar o `r#gen` |
| 5 | `impl_trait_overcaptures` | `error[E0597]: X does not live long enough` + `argument requires that X is borrowed for 'static` en el **call site** (el callee compila) | añadir `+ use<...>` en la firma del callee para congelar la captura |
| 6 | `static_mut_refs` | `error: creating a shared reference to mutable static` (en 2021 el mismo código solo avisa) | `&raw const`/`&raw mut` (o `addr_of!`) si de verdad hace falta el puntero; si no, `OnceLock`/`AtomicCell`/`Mutex` |
| 7 | `rust_2024_incompatible_pat` | `error: cannot explicitly borrow within an implicitly-borrowing pattern` + `help: remove the unnecessary binding modifier` | borrar el `ref`/`ref mut` redundante |
| 8 | `deprecated_safe_2024` | `error[E0133]: call to unsafe function set_var is unsafe and requires unsafe block` (igual para `remove_var`) | **no** envolver en `unsafe` por reflejo: inyectar la configuración por parámetro; si es imprescindible, `unsafe { }` + justificación real de exclusión de hilos |
| 9 | `edition_2024_expr_fragment_specifier` | no rompe: **amplía** lo que matchea `$e:expr` (`const { ... }`, `_`), y puede cambiar qué regla de la macro gana | si el cambio de regla no se quiere, usar `$e:expr_2021` |
| 10 | `rust_2024_prelude_collisions` | no rompe por sí mismo: el prelude 2024 trae `Future` e `IntoFuture`; colisiona con glob-imports o tipos propios de ese nombre | calificar el nombre propio o renombrarlo |
| 11 | `boxed_slice_into_iter` | `error[E0277]: a value of type Vec<u8> cannot be built from an iterator over elements of type &u8` (el item cambia de `&T` a `T`) | ajustar el tipo esperado, o `b.iter()`/`b.into_vec().into_iter()` según la intención |
| 12 | `if_let_rescope` | no da error de compilación en el caso típico: **cambia** cuándo se dropea el temporal del scrutinee (y arregla deadlocks) | si el código dependía del orden viejo, reescribir como `match` |
| 13 | `tail_expr_drop_order` | no da error: los temporales de la expresión final se dropean **antes** de las locales del bloque (2021: después) | bindear el temporal a un `let` si debe sobrevivir a las locales |
| 14 | `rust_2024_guarded_string_incompatible_syntax` | sintaxis nueva reservada (`#"..."#` con guardas) que en 2024 se parsea distinto | no escribirla; sin impacto en código normal |

Verificación por fila: 1, 2, 3, 4, 5, 6, 7, 8, 11 reproducidas con `rustc --edition 2021` vs `--edition 2024`
(mensajes literales arriba); 12 y 13 reproducidas ejecutando el binario en ambas ediciones; 9 reproducida
en sus dos direcciones; 10 reproducida (`impl Future` compila en 2024 y falla con `E0405` en 2021);
14 documentada desde el nombre y la descripción del lint `[sin verificar]`.

## 2. Cambios que no son un lint (y por eso ningún `cargo fix` los arregla)

| Cambio | Qué se observa | Acción |
|---|---|---|
| Orden de drop de la tail expression | misma compilación, distinta secuencia de `Drop` en ejecución | revisar guards/locks/handles en posición final; bindear a `let` cuando el orden importe |
| Alcance de temporales en `if let` | misma compilación, `Drop` del scrutinee antes del `else` | el cambio es la corrección: no "arreglar" el código para recuperar el orden viejo salvo dependencia real |
| Never type fallback | desde 1.100 el fallback es `!` en **todas** las ediciones | no es un ítem de migración: el riesgo ya está activo hoy (ver `1.100.md`) |
| Resolver de Cargo | un workspace **virtual** con miembros en 2024 avisa: `virtual workspace defaulting to resolver = "1" despite one or more workspace members being on edition 2024 which implies resolver = "3"` | fijar `workspace.resolver` explícitamente en el manifiesto raíz; en webfang la raíz es virtual, así que la decisión es obligatoria |
| Prelude 2024 | `Future`/`IntoFuture` disponibles sin import | borrar imports redundantes solo después de migrar |
| `let_chains` | se **habilita** en 2024 (`if let ... && let ...`) | opcional; es una ganancia, no un requisito |

Verificación: resolver comprobado creando un workspace virtual en `mktemp -d` con un miembro
`edition = "2024"` y ejecutando `cargo metadata --no-deps --offline` (warning literal arriba).

## 3. Checklist de `cargo fix --edition`

Orden probado contra la documentación de Cargo y contra los cambios de comportamiento de la ventana
(`cargo fix` cambió su selección de targets en 1.89).

```bash
# 0. árbol limpio: cargo fix escribe en el árbol y se niega a pisar cambios sin --allow-dirty
git status --short

# 1. bump de edición (raíz del workspace, en [workspace.package])
#    edition = "2024"
#    workspace.resolver = "3"        # obligatorio: la raíz es un workspace virtual

# 2. migración automática de la edición, en TODOS los targets
cargo fix --edition --all-targets --all-features

# 3. migración de idioms (lints de estilo de la edición nueva)
cargo fix --edition-idioms --all-targets --all-features

# 4. el gate real del proyecto: el warning es fallo
cargo check --all-targets --all-features
cargo clippy --all-targets --all-features -- -D warnings

# 5. comportamiento (los dos cambios de drop order NO los ve el compilador)
cargo nextest run

# 6. documentación con la nueva edición
env "RUSTDOCFLAGS=-D warnings" cargo doc --workspace --all-features --no-deps
```

Notas del checklist:

- **`--all-targets` no es opcional.** Desde 1.89 `cargo fix` usa la misma selección de targets que
  un build normal, pero `cargo fix --help` en 1.100 todavía imprime `--all-targets (default)`:
  las dos fuentes no coinciden, así que el flag se pasa siempre de forma explícita. Con él, el diff
  cubre también tests y benches (donde vive el harness de webfang).
- **`--all-features` no es opcional** en webfang: sin las features completas, `cargo fix` y
  `clippy` no ven el código bajo `cfg(feature = ...)` ni los brazos `cfg(windows)`.
- **Revisar el diff, no solo el exit code.** `cargo fix` aplica *migraciones* (sugerencias
  machine-applicable): inserta `unsafe { }` dentro de `unsafe fn`, `unsafe` en `extern`, `unsafe(...)`
  en atributos, `r#gen`, `use<...>` en firmas `impl Trait`, y elimina `ref` redundantes. Ninguno de esos
  cambios es inocuo por definición: el `unsafe` insertado hay que auditarlo, porque el compilador
  solo demuestra que el código compila, no que la invariante se sostenga.
- **Lo que `cargo fix` no toca:** el orden de `Drop` (filas 12 y 13 de la tabla), el call site de
  `env::set_var` (fila 8, donde el `unsafe` correcto muchas veces no es la respuesta), y los
  `static mut` (fila 6: la decisión entre puntero crudo y sincronización real es de diseño).
- **`#[expect]` durante la migración.** Es el patrón más útil del período: `#[expect(lint)]` sobre
  cada supresión hace que, cuando la migración elimine la causa, salte `unfulfilled_lint_expectations`
  y la limpieza sea dirigida en vez de a ojo.

## 4. Trampas específicas de este proyecto

1. **`-D warnings` convierte toda deprecación en fallo de build.** Los lints que en 2024 cambian a
   `warn` (fila 1) y los que ya venían avisando (`static_mut_refs`) dejan de ser cosméticos.
   Cualquier cifra de "warnings actuales" hay que tomarla como deuda de compilación.
2. **La edición se aplica por crate, no por workspace.** Con `edition` en `[workspace.package]` e
   herencia vía `edition.workspace = true`, el cambio es único; cualquier crate que fije su edición a
   mano queda fuera de la migración y sigue compilando con reglas 2021 (el riesgo clásico: un miembro
   olvidado donde los patrones siguen significando otra cosa).
3. **`static mut` + `OnceLock`/locks.** Es el punto donde 2024 se cruza con las reglas de concurrencia
   del proyecto: la migración mecánica a `&raw const` mantiene el estado global sin sincronizar.
   La revisión de fondo (¿`static mut` debe existir?) es de `async-concurrencia`, no de este tema.
4. **Tests y harness antes que producción.** El harness fija variables de entorno con
   `std::env::set_var` (fila 8) y usa `assert`/`matches!` en macros; migrar primero el harness
   permite correr `nextest` como red de seguridad del cambio en `crates/`.

## 5. Qué NO es de este tema

- Una API nueva de la std (aunque sea de la misma versión) es de `stdlib-*`.
- Un lint de soundness nuevo o un cambio de clasificación de lints de seguridad es de
  `errores-lints-unsafe` (se referencia, no se documenta acá).
- Tiempos de build, codegen, LTO/PGO son de `rendimiento-compilador`.
