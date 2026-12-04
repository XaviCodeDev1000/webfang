# async-concurrencia — ventana 1.81 → 1.100

Fichas nuevas de la ventana completa. Lo ya documentado por versión en
`research/async-concurrencia/1.81.md` … `1.97.md` **no se repite**; aquí van las novedades
de concurrencia/asincronía que faltaban, con su fuente primaria.

### Async closures y `AsyncFn*` en el prelude (1.85)
- versión: 1.85 | estado: estable | edición: no aplica
- fuente: https://github.com/rust-lang/rust/pull/132706 · RFC 3668
- qué cambia: `async || { … }` y los traits `AsyncFn`/`AsyncFnMut`/`AsyncFnOnce`; entran en el
  prelude de todas las ediciones.
- ejemplo mínimo:
  ```rust
  let fetch = async |url: Url| client.get(url).await;
  ```
- categoría: arquitectura
- relevancia para un crawler/scraper async: alta
- confianza: alta

### `Once::wait` / `OnceLock::wait` (1.86)
- versión: 1.86 | estado: estable | edición: no aplica
- fuente: https://doc.rust-lang.org/stable/std/sync/struct.OnceLock.html#method.wait
- qué cambia: espera bloqueante a que otro hilo termine la inicialización, sin `get_or_init`
  con una closure vacía; `wait_force` permite que el que espera complete la inicialización.
- ejemplo mínimo:
  ```rust
  let cfg = CONFIG.get_or_init(build_cfg);
  let same = CONFIG.wait();
  ```
- categoría: arquitectura
- relevancia para un crawler/scraper async: media — registro de guardas/SSRF que hoy se
  inicializa con `OnceLock` y se consulta desde varios hilos.
- confianza: alta

### `RwLockWriteGuard::downgrade` (1.92)
- versión: 1.92 | estado: estable | edición: no aplica
- fuente: https://doc.rust-lang.org/stable/std/sync/struct.RwLockWriteGuard.html#method.downgrade
- qué cambia: convierte el guard de escritura en uno de lectura sin soltarlo y sin ventana en
  la que otro escritor se cuele.
- ejemplo mínimo:
  ```rust
  let guard = lock.write().unwrap_or_else(PoisonError::into_inner);
  // ... mutación ...
  let read = guard.downgrade();
  ```
- categoría: lógica
- relevancia para un crawler/scraper async: media — publicar un estado calculado bajo
  escritura y seguir leyéndolo sin liberar el lock (solo aplica a `std::sync::RwLock`, no al
  `tokio::sync::RwLock` que usa el motor).
- confianza: alta

### `LazyLock::get` / `get_mut` / `force_mut` (1.94)
- versión: 1.94 | estado: estable | edición: no aplica
- fuente: https://doc.rust-lang.org/stable/std/sync/struct.LazyLock.html#method.get
- qué cambia: consultar si el valor ya está inicializado (`get`) o mutarlo una vez inicializado
  (`get_mut`/`force_mut`) sin pasar por `Deref` y sin forzar la inicialización.
- ejemplo mínimo:
  ```rust
  if let Some(re) = PATTERNS.get() { re.find(text) } else { None }
  ```
- categoría: ergonomía
- relevancia para un crawler/scraper async: media — tablas `LazyLock<Regex>`/`LazyLock<Vec<_>>`
  del pipeline de limpieza.
- confianza: alta

### `AtomicBool::update` / `AtomicPtr::update` / `AtomicUn::update` (1.95)
- versión: 1.95 | estado: estable | edición: no aplica
- fuente: https://doc.rust-lang.org/stable/std/sync/atomic/struct.AtomicBool.html#method.update
- qué cambia: bucle CAS encapsulado (`update`) con variante falible (`try_update`), para
  booleanos, punteros y enteros atómicos; antes se escribía `fetch_update` a mano.
- ejemplo mínimo:
  ```rust
  let was = SHUTDOWN.update(|v| !v);
  ```
- categoría: ergonomía
- relevancia para un crawler/scraper async: media — flags de cancelación/pausa compartidos
  entre tareas.
- confianza: alta

### `Atomic<T>::from_mut_slice` / `get_mut_slice` (1.98)
- versión: 1.98 | estado: estable | edición: no aplica
- fuente: https://doc.rust-lang.org/stable/core/sync/atomic/struct.Atomic.html#method.from_mut_slice
- qué cambia: tratar un `&mut [T]` como `&[Atomic<T>]` (y vuelta) sin `unsafe`, para contadores
  por índice compartidos.
- ejemplo mínimo:
  ```rust
  let counters: &[AtomicUsize] = AtomicUsize::from_mut_slice(&mut buf);
  counters[i].fetch_add(1, Ordering::Relaxed);
  ```
- categoría: seguridad
- relevancia para un crawler/scraper async: media — contadores por worker sin `Mutex`.
- confianza: alta

### `core::mem::DropGuard` (1.100)
- versión: 1.100 | estado: estable | edición: no aplica
- fuente: https://doc.rust-lang.org/stable/core/mem/struct.DropGuard.html
- qué cambia: guard que ejecuta una closure al dropearse, en la biblioteca estándar; sustituye
  el helper local de "cleanup on unwind".
- ejemplo mínimo:
  ```rust
  let _guard = DropGuard::new(|| metrics.decrement_active());
  ```
- categoría: arquitectura
- relevancia para un crawler/scraper async: media — liberar permisos/contadores al salir de
  una etapa, incluido el camino de pánico.
- confianza: alta

### `impl Default for Once` (1.100)
- versión: 1.100 | estado: estable | edición: no aplica
- fuente: https://doc.rust-lang.org/stable/std/sync/struct.Once.html#impl-Default-for-Once
- qué cambia: `Once::default()` permite derivar `Default` en structs que contienen un `Once`.
- ejemplo mínimo:
  ```rust
  #[derive(Default)]
  struct Startup { once: std::sync::Once }
  ```
- categoría: ergonomía
- relevancia para un crawler/scraper async: baja
- confianza: alta
