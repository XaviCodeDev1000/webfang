# Estado — tema `async-concurrencia` (Rust Delta, Fase 1)

Ventana recorrida: **1.81 → 1.100** (20 versiones). Fuente primaria: `_raw/versions/*.md`
(copia de `rust-lang/rust` `RELEASES.md`). Cada ficha con `estado: estable` es adoptable sin subir
MSRV (`rust-version = "1.100"`, `rustc 1.100.0`). Las APIs marcadas como inestables en 1.100 se
descartan explícitamente (1.98) aunque la nota de release las liste como estabilizadas.

| versión | estado | fichas | nota |
|---|---|---|---|
| 1.81 | procesado | 1 | `AtomicBool::fetch_not` |
| 1.82 | procesado | 3 | `Ready::into_inner`; `Waker`/`Context` en `const`; `spawn_unchecked` |
| 1.83 | procesado | 2 | `Waker::{new, data, vtable}`; semántica de carrera atómico/no-atómico |
| 1.84 | procesado | 3 | `Pin::as_deref_mut`; `Atomic*::from_ptr` en `const`; API de `Pin` en `const` |
| 1.85 | procesado | 1 | `Waker::noop` (`const fn -> &'static Waker`) |
| 1.86 | procesado | 1 | `OnceLock::wait`, `Once::{wait, wait_force}` |
| 1.87 | procesado — sin novedades | 0 | nada de concurrencia; `io::pipe` y `Box::<MaybeUninit>::write` son de otros temas |
| 1.88 | procesado — sin novedades | 0 | `get_disjoint_mut` (colecciones), `hint::select_unpredictable` (perf) |
| 1.89 | procesado | 1 | `DerefMut` para `LazyLock`/`LazyCell` |
| 1.90 | procesado | 1 | garantía de alineación de `Thread::into_raw` (API **inestable**, no adoptable) |
| 1.91 | procesado | 4 | `AtomicPtr` fetch_*; `Default` para `Pin<Box/Rc/Arc<T>>`; `thread` stack-size error; coroutines drop-live |
| 1.92 | procesado | 2 | `RwLockWriteGuard::downgrade`; bloqueo de `impl DerefMut for Pin<LocalType>` downstream |
| 1.93 | procesado | 1 | allocator global puede usar TLS y `thread::current()` |
| 1.94 | procesado | 1 | `LazyLock::{get, get_mut, force_mut}` (+ `LazyCell`) |
| 1.95 | procesado | 2 | `Atomic*::{update, try_update}`; docs de `thread::scope` vs destructores TLS |
| 1.96 | procesado | 2 | `From<T> for LazyLock/LazyCell`; bloqueo de coerción unsize a `Pin<Foo>` sin `Deref` |
| 1.97 | procesado | 2 | `pin!` sin coerción deref (soundness); `cfg(target_has_atomic_primitive_alignment)` |
| 1.98 | procesado | 2 | `env::Vars` no es `Send`/`Sync`; `Atomic<T>::from_mut` listada pero **inestable** en 1.100 |
| 1.99 | procesado | 2 | `LocalKey<Cell<T>>::update`; invariantes de `Pin::new_unchecked` ajustados |
| 1.100 | procesado | 1 | `impl Default for std::sync::Once` (no usable en `const`) |

**Total fichas: 32** en 18 versiones con contenido; 2 versiones sin novedades (1.87, 1.88).

## Verificación aplicada

Los ejemplos y las firmas de las fichas 1.82–1.100 se compilaron con el toolchain local
(`rustc 1.100.0`, `--edition 2021`) en directorios temporales fuera del worktree, no en el repo.
Cuatro casos de semántica quedaron con `confianza: baja`/`media` porque la nota de release no
describe el detalle y no hay fuente primaria adicional consultada: la carrera atómico/no-atómico
de 1.83, los valores del `cfg` de 1.97, el texto nuevo del invariante de `Pin::new_unchecked` en
1.99 y el requisito drop-live de coroutines en 1.91.

## Alcance

No se abrió código de webfang (eso es Fase 2). Cruzan a otros temas y por eso **no** se fichan acá:
`async fn` en traits / `async` closures (`lenguaje-tipos-traits`), colecciones e iteradores,
`MaybeUninit`/`unsafe`, lints y tooling, Edition 2024, perf de compilador.
