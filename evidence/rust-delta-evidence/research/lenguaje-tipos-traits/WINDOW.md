# lenguaje-tipos-traits — ventana 1.81 → 1.100

Alcance: traits, genéricos, `async fn` en traits, `const`, pattern matching y lifetimes.
Complementa `research/lenguaje-core/` (sintaxis general y edición); no duplica sus fichas.

### `#[expect]` estable (1.81)
- versión: 1.81 | estado: estable | edición: no aplica
- fuente: https://github.com/rust-lang/rust/pull/120924 (RFC 2383)
- qué cambia: `#[expect(lint)]` silencia el lint y avisa si **no** se dispara, a diferencia de
  `#[allow]` que queda obsoleto en silencio.
- ejemplo mínimo:
  ```rust
  #[expect(clippy::too_many_arguments, reason = "builder shape")]
  fn build(/* ... */) {}
  ```
- categoría: tooling
- relevancia para un crawler/scraper async: alta — el proyecto tiene 166 `#[allow(` y un solo
  `#[expect(`: cada `allow` puede quedar muerto sin que nadie lo note.
- confianza: alta

### Captura precisa en traits: `use<...>` (1.87)
- versión: 1.87 | estado: estable | edición: no aplica
- fuente: https://github.com/rust-lang/rust/pull/138128
- qué cambia: un `impl Trait` en posición de retorno dentro de un trait puede declarar qué
  genéricos/lifetimes captura (`+ use<'a, T>`), cerrando la ambigüedad de captura automática.
- ejemplo mínimo:
  ```rust
  trait Port { fn run(&self) -> impl Future<Output = ()> + use<>; }
  ```
- categoría: arquitectura
- relevancia para un crawler/scraper async: alta — los puertos con `impl Future`/RPIT en traits
  (descargador, extractor) pueden fijar el contrato de captura.
- confianza: alta

### `let` chains (1.88, solo edición 2024)
- versión: 1.88 | estado: estable | edición: 2024
- fuente: https://github.com/rust-lang/rust/pull/132833
- qué cambia: `if let … && let … && cond` y `while let … && …`, mezclando patrones irrefutables
  y refutables con expresiones booleanas.
- ejemplo mínimo:
  ```rust
  if let Some(cfg) = opts.config && cfg.retries > 0 && !cancelled {
      retry(cfg).await?;
  }
  ```
- categoría: lógica
- relevancia para un crawler/scraper async: alta — elimina `if let` anidados en preflight y en
  la política de reintentos; **requiere Edition 2024** (bloqueada por la migración).
- confianza: alta

### Argumentos `const` inferidos: `generic_arg_infer` (1.89)
- versión: 1.89 | estado: estable | edición: no aplica
- fuente: https://github.com/rust-lang/rust/pull/141610
- qué cambia: `_` como argumento `const` en genéricos (`ArrayVec<u8, _>`), infiriendo el valor
  del contexto.
- ejemplo mínimo:
  ```rust
  fn take(buf: [u8; N]) -> [u8; _] { buf }
  ```
- categoría: ergonomía
- relevancia para un crawler/scraper async: baja-media — buffers de tamaño fijo en codecs.
- confianza: alta

### `if let` guards en brazos de `match` (1.95)
- versión: 1.95 | estado: estable | edición: no aplica
- fuente: https://github.com/rust-lang/rust/pull/141295
- qué cambia: un brazo de `match` admite `Pat if let Some(x) = expr` como guarda, sin anidar un
  `match`/`if let` dentro del brazo.
- ejemplo mínimo:
  ```rust
  match event {
      Event::Fetch(page) if let Some(limit) = page.limit => handle(page, limit),
      Event::Fetch(page) => handle_unbounded(page),
      _ => {}
  }
  ```
- categoría: lógica
- relevancia para un crawler/scraper async: media — clasificación de eventos del crawler con
  condiciones que dependen de un `Option` del payload.
- confianza: alta

### Tipo `!` (never) estabilizado (1.100)
- versión: 1.100 | estado: estable | edición: no aplica
- fuente: https://github.com/rust-lang/rust/pull/155499
- qué cambia: `!` es un tipo estable; `Infallible` pasa a ser alias de `!`, el fallback del
  never type cambia en todas las ediciones y los patrones `box` dejan de ser sintaxis válida.
- ejemplo mínimo:
  ```rust
  fn abort_forever() -> ! { loop { std::thread::park() } }
  ```
- categoría: lógica
- relevancia para un crawler/scraper async: media — `Result<T, !>` en tareas que no fallan y
  funciones de salida; el cambio de fallback es un riesgo de compilación a vigilar.
- confianza: alta

### Coerciones que descartan el principal del trait object (1.84)
- versión: 1.84 | estado: estable | edición: no aplica
- fuente: https://github.com/rust-lang/rust/pull/131857
- qué cambia: `Box<dyn Error + Send + Sync>` puede coercionar a `Box<dyn Error>` (y quitar
  `+ Send`/`+ Sync`) sin reenvolver.
- ejemplo mínimo:
  ```rust
  fn erase(e: Box<dyn std::error::Error + Send + Sync>) -> Box<dyn std::error::Error> { e }
  ```
- categoría: arquitectura
- relevancia para un crawler/scraper async: alta — el funnel guarda
  `Box<dyn Error + Send + Sync>` y hay bordes que solo necesitan `Box<dyn Error>`.
- confianza: alta

### Upcasting de trait objects a supertraits (1.86)
- versión: 1.86 | estado: estable | edición: no aplica
- fuente: https://github.com/rust-lang/rust/pull/134367
- qué cambia: `dyn Sub` puede usarse como `dyn Super` cuando `Sub: Super`, sin `as` manual ni
  método de puente.
- ejemplo mínimo:
  ```rust
  trait Port: Send + Sync {}
  fn as_send(p: &dyn Port) -> &(dyn Send + Sync) { p }
  ```
- categoría: arquitectura
- relevancia para un crawler/scraper async: alta — degradar `Arc<dyn PortCompleto>` a un trait
  base para inyección o test.
- confianza: alta

### Safety y ABI: `unsafe extern` y atributos `unsafe(...)` (1.82)
- versión: 1.82 | estado: estable | edición: no aplica
- fuente: https://github.com/rust-lang/rust/pull/127921 · https://github.com/rust-lang/rust/pull/128771
- qué cambia: los bloques `extern` deben marcarse `unsafe extern`, y los atributos con
  implicaciones de seguridad (`no_mangle`, `export_name`, `link_section`) se escriben
  `#[unsafe(...)]`.
- ejemplo mínimo:
  ```rust
  unsafe extern "C" { fn sqlite3_libversion() -> *const c_char; }
  #[unsafe(no_mangle)] pub extern "C" fn cb() {}
  ```
- categoría: seguridad
- relevancia para un crawler/scraper async: media — el proyecto tiene FFI de consola en
  Windows y `unsafe` acotado; la forma nueva evita atributos "inocentes".
- confianza: alta
