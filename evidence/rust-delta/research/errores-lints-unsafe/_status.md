# Estado — errores-lints-unsafe (Fase 1)

Tema: modelo de errores (`std::error::Error`, `Box<dyn Error>`, `From`/`TryFrom`/`?`, patrones
`thiserror`, panics y `panic::Location`), `unsafe`/soundness (`unsafe_op_in_unsafe_fn`,
`unsafe extern`, `offset_of!`, `MaybeUninit`, `NonNull`, `CStr`/`CString`, `#[repr]`, punteros
estrictos) y lints de seguridad/soundness emitidos por el compilador (no clippy).

Ventana: 1.81 → 1.100 (20/20 versiones leídas de `_raw/versions/<version>.md`).
Datos duros del BRIEF (no re-verificados): `edition = "2021"`, `rust-version = "1.100"`,
`rustc 1.100.0`. Todo lo estable de la ventana es adoptable sin subir MSRV.

| versión | fecha | fichas | estado | nota |
|---|---|---|---|---|
| 1.81 | 2024-09-05 | 6 | completo | `core::error`, abort de pánico en `extern "C"`, `PanicHookInfo`/`PanicMessage`, `assert_unchecked`, `transmute`/`offset_from` |
| 1.82 | 2024-10-17 | 7 | completo | `unsafe extern`, atributos `unsafe(...)`, `&raw`, `offset_of!` anidado, `MaybeUninit` en Box/Rc/Arc |
| 1.83 | 2024-11-28 | 5 | completo | nuevas `ErrorKind` de red/fs, fn-pointer casts, ABI no soportada, `const extern`, `catch_unwind` y excepciones foráneas |
| 1.84 | 2025-01-09 | 5 | completo | `dangling_pointers_from_temporaries`, provenance estricta, drop glue en `extern "C"`, `CString`/`String` `TryFrom`, `-Ctarget-feature` |
| 1.85 | 2025-02-20 | 5 | completo | `fn_addr_eq` + lint de comparación de fn pointers, `unused_attributes` para `no_mangle`+`export_name`, `ErrorKind::QuotaExceeded`/`CrossesDevices`, `c_char`, panics con `library/` |
| 1.86 | 2025-04-03 | 6 | completo | `#[target_feature]` seguro, `missing_abi`, no-nulidad en const eval, debug-assert de puntero nulo, `FromBytesWithNulError` enum, `cenum_impl_drop_cast` |
| 1.87 | 2025-05-15 | 5 | completo | `ptr_cast_add_auto_to_object` error, `offset_from_unsigned`, `std::arch` seguro + `unused_unsafe`, ABI en dependencias, `Debug` con metadata |
| 1.88 | 2025-06-26 | 6 | completo | `dangerous_implicit_autorefs`, `invalid_null_arguments`, `mod ffi::c_str`, `Default` de punteros, `naked`, ABI vectorial |
| 1.89 | 2025-08-07 | 7 | completo | `dangerous_implicit_autorefs` deny, `ptr::copy_*` self-init, `i128` en `improper_ctypes_definitions`, `repr128`, `NonNull` provenance, ABI `stdcall`, `Result::flatten` |
| 1.90 | 2025-09-18 | 6 | completo | `volatile` en memoria no-Rust/addr 0, static auto-escritura en const-eval, constantes con memoria mutable, `CStr` `PartialEq`, ABIs rechazadas, `IntErrorKind` |
| 1.91 | 2025-10-30 | 7 | completo | `dangling_pointers_from_locals`, `integer_to_ptr_transmutes`, `payload_as_str`, `Location::file`, thread id en pánico, variádicas por ABI, stack de hilo |
| 1.92 | 2025-12-11 | 7 | completo | `MaybeUninit` documentado, `&raw` en `union`, lints de `!`→`unsafe` deny, `file_as_c_str`, backtraces con `panic=abort`, `must_use` de `Result<_, !>`, `track_caller`+`no_mangle` |
| 1.93 | 2026-01-22 | 8 | completo | `deref_nullptr` deny, `MaybeUninit` de slices, `as_array` en punteros, `Vec`/`String::into_raw_parts`, `const_item_interior_mutations`, `function_casts_as_integer`, `repr(C)`/`repr(transparent)` FCW |
| 1.94 | 2026-03-05 | 1 | completo | sólo `ambiguous_panic_imports`; sin novedades de `unsafe`/soundness |
| 1.95 | 2026-04-16 | 6 | completo | `as_ref_unchecked`/`as_mut_unchecked`, `MaybeUninit<[T; N]>`, `Layout::dangling_ptr`/`repeat*`, padding en const-eval, `bool: TryFrom<int>`, CVE de musl |
| 1.96 | 2026-05-28 | 6 | completo | validez sin nulo, `uninhabited_static` deny, `export_name` duplicado, `AssertUnwindSafe: From`, `repr(Int)` con ZST inhabitado, `-Csoft-float` eliminado |
| 1.97 | 2026-07-09 | 6 | completo | `WSAESHUTDOWN`→`BrokenPipe`, `export_name` vacío, validación de `link_name`/`link`, `varargs_without_pattern` en deps, codificación de enums, `must_use` con `!` |
| 1.98 | 2026-08-20 | 8 | completo | `invalid_runtime_symbol_definitions` deny, `c_void_returns`, `Location<'static>`, `repr(transparent)` estricto, `transmute` con `repr`, `unsafe_code` en atributos, `Box::as_ptr`, `bool::ok_or`/`map_or_default` |
| 1.99 | 2026-10-01 | 11 | completo | `UnsafeCell` sin `get`, `no_mangle_generic_items` error, símbolos POSIX, `raw_borrows_via_references`, C-variádicas + `VaList`, `transmute_copy`, `size_of_val_raw`, `Vec/Box` non-null parts, `union` con tag, `extern static` sin promoción, `unconditional_panic` |
| 1.100 | 2026-11-12 | 10 | completo | never type/`Infallible = !`, allocators personalizados, `extern "custom"`, `aligned_fields_in_packed` deny, `repr` repetido, `volatile` con trap, `ENOTSUP`→`Unsupported`, `UnsafeCell::{replace,as_*_unchecked}`, lints de drop con `drop_in_place`, ABI Rust x86 con SSE |

Total: 20/20 versiones, 128 fichas.

## Cómo se verificó

- Fuente cruda: `evidence/rust-delta/_raw/versions/*.md` (leída una vez por versión).
- Niveles de lint citados como "verificado en el listing de 1.100": contrastados contra
  `~/.rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu/share/doc/rust/html/rustc/lints/listing/`
  (`warn-by-default.html`, `deny-by-default.html`, `allowed-by-default.html`), que es la copia
  local de `doc.rust-lang.org/rustc/lints/listing/*`.
- Semántica de `#[target_feature]`: verificada en
  `.../share/doc/rust/html/reference/attributes/codegen.html`.
- `unused_attributes` para `no_mangle`+`export_name`: confirmado en el cuerpo del PR
  https://github.com/rust-lang/rust/pull/131558 (vía API de GitHub, sólo lectura).
- El resto: la nota de release enlazada, con `confianza: media` cuando el detalle no se verificó
  y `confianza: baja` reservada (no fue necesaria: ninguna ficha quedó sin fuente primaria).

## Límites respetados

- Sólo se escribió en `evidence/rust-delta/research/errores-lints-unsafe/`.
- No se abrió código de webfang (eso es Fase 2) ni se usó `grep`/`Read` sobre `.rs`.
- No se descargó `RELEASES.md` ni los archivos de versión de nuevo.
