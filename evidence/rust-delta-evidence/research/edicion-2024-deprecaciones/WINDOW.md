# edicion-2024-deprecaciones — ventana 1.81 → 1.100

La edición y todo lo que deja de funcionar o cambia de forma. Es el cubo que cruza lenguaje,
tooling y compatibilidad; se documenta aquí y se referencia desde los demás.

### Edition 2024 estable (1.85)
- versión: 1.85 | estado: estable | edición: 2024
- fuente: https://doc.rust-lang.org/edition-guide/rust-2024/index.html · https://github.com/rust-lang/rust/pull/133349
- qué cambia: `edition = "2024"` disponible. Reglas que rompen código: ámbito de temporales en
  `if let`, `gen` como palabra clave reservada, `unsafe extern` obligatorio, atributos `unsafe(...)`,
  captura precisa de closures y `resolver = "3"` por defecto.
- ejemplo mínimo:
  ```toml
  [workspace.package]
  edition = "2024"
  ```
- categoría: arquitectura
- relevancia para un crawler/scraper async: alta — única migración de edición de la ventana;
  webfang sigue en 2021 (`Cargo.toml:15`).
- confianza: alta

### `let` chains, solo en 2024 (1.88)
- versión: 1.88 | estado: estable | edición: 2024
- fuente: https://github.com/rust-lang/rust/pull/132833
- qué cambia: `if let … && …` y `while let … && …`; en 2021 sigue siendo un error.
- ejemplo mínimo:
  ```rust
  if let Some(x) = a && let Some(y) = b { use_(x, y); }
  ```
- categoría: lógica
- relevancia para un crawler/scraper async: alta — el preflight y los reintentos tienen `if let`
  anidados.
- confianza: alta

### `wasm32-wasi` eliminado y `PanicInfo` renombrado (1.81 / 1.84)
- versión: 1.81 y 1.84 | estado: estable (eliminación) | edición: no aplica
- fuente: https://github.com/rust-lang/rust/pull/115974 · https://github.com/rust-lang/compiler-team/issues/607
- qué cambia: `std::panic::PanicInfo` pasa a `PanicHookInfo` (alias deprecado), y el target
  `wasm32-wasi` se elimina en favor de `wasm32-wasip1`.
- ejemplo mínimo:
  ```rust
  fn hook(info: &std::panic::PanicHookInfo<'_>) { /* ... */ }
  ```
- categoría: lógica
- relevancia para un crawler/scraper async: baja
- confianza: alta

### `#[bench]` de-estabilizado y `#[expect]` (1.81 / 1.88)
- versión: 1.81 y 1.88 | estado: estable | edición: no aplica
- fuente: https://github.com/rust-lang/rust/pull/120924 · https://github.com/rust-lang/rust/pull/134273
- qué cambia: `#[bench]` sin `custom_test_frameworks` deja de aceptarse (el proyecto usa
  criterion), y `#[expect]` sustituye a `#[allow]` cuando la ausencia del lint debe fallar.
- ejemplo mínimo:
  ```rust
  #[expect(clippy::unwrap_used, reason = "test")]
  fn t() { Option::<u8>::None.unwrap(); }
  ```
- categoría: tooling
- relevancia para un crawler/scraper async: alta — 166 `#[allow(` frente a 1 `#[expect(`.
- confianza: alta

### Temporales de `if let` y macros de formato (1.85 / 1.91)
- versión: 1.85 y 1.91 | estado: estable | edición: 2024
- fuente: https://doc.rust-lang.org/edition-guide/rust-2024/temporary-if-let-scope.html · https://github.com/rust-lang/rust/pull/145342
- qué cambia: en 2024 el temporal de un `if let` se destruye antes del `else`; 1.91 extiende el
  ámbito restringido a `pin!`, `format_args!`, `write!` y `writeln!` en el scrutinee.
- ejemplo mínimo:
  ```rust
  if let Some(v) = mutex.lock().ok() { /* v no sobrevive al else en 2024 */ }
  ```
- categoría: lógica
- relevancia para un crawler/scraper async: alta — el repo usa `let … else` y locks en
  condiciones; la regla nueva puede cambiar qué vive en el `else`.
- confianza: alta

### Macros de la std por prelude (1.94)
- versión: 1.94 | estado: estable (cambio de comportamiento) | edición: no aplica
- fuente: https://github.com/rust-lang/rust/pull/139493
- qué cambia: `matches!`, `assert!`, etc. llegan por prelude y no por `#[macro_use]` inyectado;
  un glob-import con el mismo nombre pasa a ser ambiguo.
- ejemplo mínimo:
  ```rust
  use crate::macros::*;   // si define `matches`, ahora es ambiguo con el de std
  ```
- categoría: lógica
- relevancia para un crawler/scraper async: baja-media — el repo define macros propias en tests.
- confianza: alta

### Deprecaciones acumuladas (1.86 → 1.99)
- versión: 1.86–1.99 | estado: estable (deprecación) | edición: no aplica
- fuente: https://github.com/rust-lang/rust/pull/153873 · https://github.com/rust-lang/rust/pull/146882 · https://github.com/rust-lang/rust/pull/134300
- qué cambia: se retiran `#![no_start]`/`#![crate_id]` (1.86), `std::char` constantes/funciones
  (1.97) y los módulos integrales legacy `std::i32::MAX` (1.99); `lib.plugin` ya había caído en
  1.81. `home_dir` se des-deprecó en 1.87.
- ejemplo mínimo:
  ```rust
  let max = i32::MAX;          // std::i32::MAX quedó deprecado
  ```
- categoría: tooling
- relevancia para un crawler/scraper async: media — barrido de `rg 'std::(i|u)(8|16|32|64|128|size)::'`.
- confianza: alta

### Never type en todas las ediciones (1.100)
- versión: 1.100 | estado: estable | edición: todas
- fuente: https://github.com/rust-lang/rust/pull/155499 · https://github.com/rust-lang/rust/pull/156749
- qué cambia: `!` estable, `Infallible = !`, el fallback del never type cambia **en todas las
  ediciones** y los patrones `box` dejan de ser sintaxis válida.
- ejemplo mínimo:
  ```rust
  fn die() -> ! { std::process::abort() }
  let x: Result<(), !> = Ok(());   // ya no exige comprobar el error
  ```
- categoría: lógica
- relevancia para un crawler/scraper async: media — `Result<T, !>` en tareas infalibles y
  riesgo de compilación por el fallback.
- confianza: alta
