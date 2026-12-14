# errores-lints-unsafe — ventana 1.81 → 1.100

Errores, lints y `unsafe`. Complementa `research/errores-seguridad-unsafe/1.81.md` … `1.93.md`.
Aquí van las novedades de la ventana que faltaban para el cubo "errores + lints + unsafe".

### `core::error` y `#[expect]` (1.81)
- versión: 1.81 | estado: estable | edición: no aplica
- fuente: https://doc.rust-lang.org/stable/core/error/index.html · https://github.com/rust-lang/rust/pull/120924
- qué cambia: el trait `Error` vive en `core` (usable en `no_std`), y `#[expect(lint)]` falla si
  la expectativa no se cumple.
- ejemplo mínimo:
  ```rust
  #[expect(dead_code, reason = "kept for the error chain")]
  struct Legacy;
  ```
- categoría: tooling
- relevancia para un crawler/scraper async: alta — el funnel usa `thiserror`; `#[expect]`
  convierte un `#[allow]` muerto en error.
- confianza: alta

### `PanicInfo` → `PanicHookInfo` (1.81)
- versión: 1.81 | estado: estable (alias deprecado) | edición: no aplica
- fuente: https://github.com/rust-lang/rust/pull/115974
- qué cambia: `std::panic::PanicInfo` pasa a `PanicHookInfo`; `core::panic::PanicInfo` sigue
  existiendo pero es otro tipo. El alias avisa desde 1.82.
- ejemplo mínimo:
  ```rust
  std::panic::set_hook(Box::new(|info: &std::panic::PanicHookInfo| { /* ... */ }));
  ```
- categoría: lógica
- relevancia para un crawler/scraper async: media — hay un panic hook en el servidor MCP.
- confianza: alta

### `unsafe extern` y atributos `unsafe(...)` (1.82)
- versión: 1.82 | estado: estable | edición: no aplica
- fuente: https://github.com/rust-lang/rust/pull/127921 · https://github.com/rust-lang/rust/pull/128771
- qué cambia: bloques `extern` marcados `unsafe extern`; `no_mangle`/`export_name`/`link_section`
  se escriben `#[unsafe(...)]`, de modo que el `unsafe` se ve en el atributo.
- ejemplo mínimo:
  ```rust
  unsafe extern "C" { fn GetStdHandle(id: u32) -> *mut c_void; }
  #[unsafe(no_mangle)] pub extern "C" fn cb() {}
  ```
- categoría: seguridad
- relevancia para un crawler/scraper async: media — FFI de consola Windows.
- confianza: alta

### `dangerous_implicit_autorefs` deny-by-default (1.89)
- versión: 1.89 | estado: estable (lint) | edición: no aplica
- fuente: https://github.com/rust-lang/rust/pull/141661
- qué cambia: el auto-ref implícito al desreferenciar un puntero crudo deja de compilar; obliga a
  una referencia explícita o a `&raw`.
- ejemplo mínimo:
  ```rust
  let n = unsafe { (&*p).len() }; // explícito: ok
  ```
- categoría: seguridad
- relevancia para un crawler/scraper async: media — borde `unsafe` de plataforma.
- confianza: alta

### `mismatched_lifetime_syntaxes` (1.89)
- versión: 1.89 | estado: estable (warn) | edición: no aplica
- fuente: https://github.com/rust-lang/rust/pull/138677
- qué cambia: avisa cuando el mismo lifetime aparece con sintaxis distintas entre parámetros y
  retorno, justo donde confundir `&'a T` con `&T` cambia el contrato.
- ejemplo mínimo:
  ```rust
  fn f<'a>(x: &'a u8) -> &'a u8 { x }   // consistente
  ```
- categoría: seguridad
- relevancia para un crawler/scraper async: baja
- confianza: alta

### `dangling_pointers_from_locals` e `integer_to_ptr_transmutes` (1.91)
- versión: 1.91 | estado: estable (warn) | edición: no aplica
- fuente: https://github.com/rust-lang/rust/pull/144322 · https://github.com/rust-lang/rust/pull/144531
- qué cambia: se avisa al devolver un puntero a un local que muere, y al convertir un entero en
  puntero por `transmute` (la vía correcta es `with_exposed_provenance`).
- ejemplo mínimo:
  ```rust
  let p = 0x1000usize as *const u8;          // integer_to_ptr_transmutes
  let q = std::ptr::with_exposed_provenance::<u8>(0x1000);
  ```
- categoría: seguridad
- relevancia para un crawler/scraper async: baja
- confianza: alta

### `deref_nullptr` deny-by-default (1.93)
- versión: 1.93 | estado: estable (lint) | edición: no aplica
- fuente: https://github.com/rust-lang/rust/pull/148122
- qué cambia: desreferenciar un puntero nulo (aunque sea para tomar una referencia que no se lee)
  pasa de aviso a error.
- ejemplo mínimo:
  ```rust
  // let x = unsafe { &*std::ptr::null::<u8>() }; // deny
  ```
- categoría: seguridad
- relevancia para un crawler/scraper async: baja
- confianza: alta

### `uninhabited_static` deny y `repr(Int)` (1.96)
- versión: 1.96 | estado: estable (lint) | edición: no aplica
- fuente: https://github.com/rust-lang/rust/pull/152853 · https://github.com/rust-lang/rust/pull/146989
- qué cambia: un `static` de tipo inhabitado es deny (incluidas dependencias), y se corrige el
  layout de enums `repr(Int)` con campos de tipos inhabitados de tamaño cero.
- ejemplo mínimo:
  ```rust
  static NEVER: ! = loop {}; // deny: uninhabited_static
  ```
- categoría: seguridad
- relevancia para un crawler/scraper async: baja
- confianza: media

### `invalid_runtime_symbol_definitions` deny (1.98)
- versión: 1.98 | estado: estable (lint) | edición: no aplica
- fuente: https://github.com/rust-lang/rust/pull/155521
- qué cambia: define símbolos de runtime (`memcpy`, `memset`, `strlen`, …) es deny por defecto;
  un `#[no_mangle]` accidental sobre esos nombres deja de compilar en silencio.
- ejemplo mínimo:
  ```rust
  // #[unsafe(no_mangle)] pub extern "C" fn memcpy(..) {} // deny
  ```
- categoría: seguridad
- relevancia para un crawler/scraper async: baja-media — el proyecto enlaza C (BoringSSL,
  SQLite) y un símbolo de runtime definido por accidente sería un fallo difícil de diagnosticar.
- confianza: alta

### `Pin::new_unchecked` y acceso a `UnsafeCell` (1.99)
- versión: 1.99 | estado: estable (contrato) | edición: no aplica
- fuente: https://github.com/rust-lang/rust/pull/156935 · https://github.com/rust-lang/rust/pull/159730
- qué cambia: se ajustan las invariantes de seguridad de `Pin::new_unchecked` y se garantiza que
  el contenido de `UnsafeCell` puede accederse sin pasar por `get`; `invalid_reference_casting`
  se ajusta en consecuencia.
- ejemplo mínimo:
  ```rust
  // el contrato documentado de Pin::new_unchecked cambia: releerlo antes de tocar el borde unsafe
  ```
- categoría: seguridad
- relevancia para un crawler/scraper async: baja
- confianza: media

### `aligned_fields_in_packed` y `#[repr]` repetido (1.100)
- versión: 1.100 | estado: estable (lint) | edición: no aplica
- fuente: https://github.com/rust-lang/rust/pull/162160 · https://github.com/rust-lang/rust/pull/157036
- qué cambia: un campo con `repr(align)` dentro de un `repr(packed)` pasa de error a lint
  deny-by-default `aligned_fields_in_packed`, y se avisa por `#[repr(..)]` repetidos.
- ejemplo mínimo:
  ```rust
  #[repr(packed)]
  struct Header { #[repr(align(8))] ts: u64 } // deny por aligned_fields_in_packed
  ```
- categoría: seguridad
- relevancia para un crawler/scraper async: baja
- confianza: alta
