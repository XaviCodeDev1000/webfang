# Estado — revisión `async-concurrencia` (Rust Delta, Fase 2)

Ventana revisada: **1.81 → 1.100 (20/20)** contra el código de este worktree
(`head` = `23abe0f99761`, idéntico a `main`). Insumo: `research/async-concurrencia/` (20 versiones +
`_status.md`, 32 fichas).

Método: CodeDB CLI con la raíz absoluta de este worktree (`codedb <WT> word|search|read|outline`),
nunca `rg`/`grep` sobre `.rs`. Cero coincidencias en `crates/` se registra como evidencia
("CodeDB sin coincidencias en crates/"). Las firmas y la disponibilidad de cada API citada se
verificaron con `rustc 1.100.0` en `/tmp/rd-async-probe.NmPUFj` (fuera del worktree).

## Veredictos por versión

| versión | fichas | ADOPTAR | EVALUAR | IGNORAR | foco |
|---|---|---|---|---|---|
| 1.81 | 1 | 0 | 0 | 1 | `AtomicBool::fetch_not` |
| 1.82 | 3 | 0 | 0 | 3 | `Ready::into_inner`; `Waker`/`Context` en `const`; `spawn_unchecked` |
| 1.83 | 2 | 0 | 0 | 2 | `Waker::{new,data,vtable}`; carrera atómico/no-atómico |
| 1.84 | 3 | 0 | 0 | 3 | `Pin::as_deref_mut`; `Atomic*::from_ptr`; `Pin` en `const` |
| 1.85 | 1 | 0 | 0 | 1 | `Waker::noop` |
| 1.86 | 1 | 0 | 0 | 1 | `OnceLock::wait`, `Once::{wait,wait_force}` |
| 1.87 | 0 | — | — | — | sin novedades del tema |
| 1.88 | 0 | — | — | — | sin novedades del tema |
| 1.89 | 1 | 0 | 0 | 1 | `DerefMut` para `LazyLock`/`LazyCell` |
| 1.90 | 1 | 0 | 0 | 1 | alineación de `Thread::into_raw` (API inestable) |
| 1.91 | 4 | 0 | 0 | 4 | `AtomicPtr` fetch_*; `Default` para `Pin<Box/Rc/Arc>`; stack-size; coroutines |
| 1.92 | 2 | 0 | 0 | 2 | `RwLockWriteGuard::downgrade`; `DerefMut for Pin<LocalType>` |
| 1.93 | 1 | 0 | 0 | 1 | allocator global con TLS |
| 1.94 | 1 | 0 | 0 | 1 | `LazyLock::{get,get_mut,force_mut}` |
| **1.95** | 2 | **1** | 0 | 1 | `Atomic*::{update,try_update}`; docs de `thread::scope` |
| 1.96 | 2 | 0 | 0 | 2 | `From<T> for LazyLock/LazyCell`; coerción unsize a `Pin<Foo>` |
| 1.97 | 2 | 0 | 0 | 2 | `pin!` sin coerción deref; `cfg(target_has_atomic_primitive_alignment)` |
| 1.98 | 2 | 0 | 0 | 2 | `env::Vars` no `Send`/`Sync`; `Atomic<T>::from_mut` (E0658) |
| 1.99 | 2 | 0 | 0 | 2 | `LocalKey<Cell<T>>::update`; invariantes de `Pin::new_unchecked` |
| 1.100 | 1 | 0 | 0 | 1 | `impl Default for std::sync::Once` |

**Total: 32 fichas revisadas → 1 ADOPTAR · 0 EVALUAR · 31 IGNORAR.**
(Dos versiones sin fichas: 1.87, 1.88.)

El tema es el más "quieto" de la misión: la std estabilizó mucha ergonomía de atómicos y `LazyLock`
en esta ventana, pero webfang ya está escrito en el subconjunto correcto — contadores atómicos
simples, `OnceLock`/`LazyLock` sólo como `static`, cero `thread_local!`, cero `impl Future` manual,
cero waker artesanal, cero estructura lock-free.

## Top 5 recomendaciones

1. **ADOPTAR — `AtomicU8::update` en el registro de terminación.**
   `crates/webfang_core/src/cli/shutdown/mod.rs:297-302` descarta el `Result` de un
   `compare_exchange(RECORD_NONE, record, AcqRel, Acquire)` con `let _ =`. Sustituirlo por
   `OBSERVED_TERMINATION.update(AcqRel, Acquire, |cur| if cur == RECORD_NONE { record } else { cur })`
   borra el `let _ =` y deja explícita la regla "first event wins". Verificado en esta revisión con
   `rustc 1.100.0`: `update(AcqRel, Acquire, f)` compila, corre y conserva el primer evento
   (`probe2.rs`: assert "first event wins" pasado). S, riesgo bajo. No tocar `take_interrupted_exit`
   (`swap` es lo correcto ahí).

2. **ADOPTAR como regla de casa — CAS siempre con `update`/`try_update`.**
   `word compare_exchange_weak` → **0** en `crates/`; `word compare_exchange` → **2**, y
   `crates/webfang_core/src/application/pipeline/executor.rs:95` es un comentario, no código. O sea:
   hoy no hay bucles CAS a mano, y el único uso real es el del punto 1. Congelar la forma
   (`update`/`try_update`, nunca `compare_exchange_weak` con `continue` manual) evita que el primer
   CAS nuevo se escriba a mano. `try_update` devuelve `Result<T, T>` y su closure recibe el valor
   actual y devuelve `Option<T>` (`None` aborta el CAS) — semántica verificada en `probe2.rs`
   (`Ok(5)`, `Err(9)`).

3. **EVALUAR (hallazgo de política, no de delta) — 4 `.write()` de producción que descartan trabajo
   al envenenarse el lock.** `AGENTS.md` prohíbe en producción `if let Ok(..) = mutex.lock()`
   ("silently drops work"); el árbol lo hace sobre `std::sync::RwLock` en:
   `crates/webfang_core/src/application/crawler/crawl_scheduler.rs:125` (`record_visit`: el hash dice
   "visitado" pero el espejo de checkpoint pierde la URL),
   `crates/webfang_core/src/application/crawler/crawl_task/fetch.rs:61` (el ban por WAF se pierde en
   silencio), `crates/webfang_core/src/application/crawler/engine.rs:462` y
   `crates/webfang_core/src/application/crawler/engine/checkpoint.rs:240` (la restauración de
   dominios baneados del checkpoint se pierde en silencio). Los cuatro locks son
   `std::sync::RwLock` (se envenenan al paniquear el escritor), no `tokio::sync::RwLock`. Ninguno cruza
   un `.await` (las cuatro
   son funciones sync, y los módulos llevan `#![deny(clippy::await_holding_lock)]`). Arreglo
   alineado con la regla: `PoisonError::into_inner()` y seguir. M, riesgo medio (toca el camino de
   checkpoint). Dueño de la regla de poison: `errores-lints-unsafe`.

4. **EVALUAR (guarda de verificación) — dos "estabilizaciones" listadas que la 1.100 no ofrece.**
   `Atomic<T>::from_mut`/`get_mut_slice`/`from_mut_slice` (1.98) y `Thread::into_raw` (1.90) siguen
   en `E0658` (`generic_atomic` #130539, `thread_raw` #97523) con `rustc 1.100.0`; ambas confirmadas
   en esta revisión (`d2.rs`, `d3.rs`). Consecuencia práctica: ninguna recomendación del tema puede
   basarse en "lo dice RELEASES.md"; el criterio es que compile en la MSRV declarada. 0 uso en
   `crates/` de `atomic::Atomic<` y de `into_raw`.

5. **EVALUAR con disparador — `RwLockWriteGuard::downgrade` (1.92) y `OnceLock::wait` (1.86) quedan
   disponibles pero sin sitio.** Verificado que ambas existen y corren en 1.100 (`d4.rs`:
   `downgraded: 1` con `RwLockWriteGuard::downgrade(w)`, que es **función asociada**, no método;
   `d5.rs`: `wait: 7`). Hoy no hay patrón `write()` → `drop()` → `read()` sobre la misma celda (los
   4 `.write()` de producción terminan en su expresión y la lectura de `visited_urls` ocurre en otro
   punto, `crawl_scheduler.rs:163`), y `wait` es bloqueante: en rutas async la respuesta correcta
   sigue siendo `get_or_init`. Disparador para revisitar: un snapshot de checkpoint que necesite
   convertir el write guard en read guard sin ventana de carrera, o un hilo que deba *observar* la
   inicialización de otro sin ser candidato a hacerla.

## Búsquedas transversales pedidas (resultado)

| patrón | resultado en `crates/` |
|---|---|
| bucles `compare_exchange_weak` a mano | **0** |
| `compare_exchange` | 2 (1 real: `cli/shutdown/mod.rs:297`; 1 comentario: `pipeline/executor.rs:95`) |
| `drop(write)` seguido de `read()` sobre la misma celda | **0** (4 `.write()`, todos completos en su expresión) |
| `RawWaker`/`RawWakerVTable`/`impl Future` manual | **0** |
| `thread_local!` / `LocalKey` | **0** (nada de `LocalKey<Cell<T>>::update`) |
| `pin!(` | **0** (todo el pinning es `Box::pin(..)`, 46 sitios) |
| `Pin::new_unchecked` | **0** (el único `new_unchecked` es el constructor de `UrlPath`, `adapters/url_path.rs:80`) |
| `LazyLock` no-`static` | **0** de 62 sitios: todos `static` |
| `LazyCell` | **0** |
| `atomic::Atomic<` / `from_mut` | **0** |
| `target_has_atomic*` | **0** |
| `env::vars()` en producción | 2 sitios, ambos `.collect()` inmediato (`cli/args/mod.rs:315-319`, `domain/local_secret_store.rs:51-54`) |
| `std::sync::Once` | 14, todos `static … = Once::new()` |
| `if let Ok(..)` sobre un lock | 1, y es de test (`crates/webfang_core/tests/common/trace_capture.rs:97`); en producción el patrón aparece **4 veces, todas sobre `.write()`** de `std::sync::RwLock` |
| `Ordering::*` | SeqCst 40 (13 en producción), Relaxed 33, Acquire 4, AcqRel 3, Release 2 |

Sobre los `Ordering`: **no se recomienda cambiar ninguno**. Los 13 `SeqCst` de producción son
contadores y flags de apagado (`crawl_task/errors.rs:137`, `engine/lifecycle.rs:71`,
`url_filter.rs:131`, `pipeline/executor.rs:159`, `cli/url_discovery.rs:508`,
`domain/repository.rs:228`, `infrastructure/crawler/retry_policy.rs:127`,
`ssrf/resolution_pair.rs:135`, `chromiumoxide_downloader/settle.rs:146`, `crawl_task.rs:303`,
`engine/summary.rs:28`, `webfang_mcp/src/bin/mcp_server_stdio.rs:89`,
`webfang_benchmark/src/corpus.rs:115`); relajarlos es una decisión de corrección de memoria que
exige análisis por celda y no la habilita ninguna novedad de esta ventana. Los `Relaxed` existentes
(`cli/commands/connect/atomic_write.rs:26`, `infrastructure/export/record_store.rs:62`) están en el
mismo régimen. No hay "Ordering mal elegido" demostrable sin un modelo de memoria por celda; queda
como observación, no como cambio.

## `.lock().expect()` / `.lock().unwrap()` en producción: ninguno

- `.lock().expect(` → 11 coincidencias, **todas** en módulos de test:
  `crates/webfang_core/src/domain/clock.rs:110` es `MockClock` (permitido explícitamente por
  `AGENTS.md`: "a poisoned test clock is a test bug"),
  `crates/webfang_core/src/application/elastic_ingestion.rs:490` está dentro de `#[cfg(test)] mod
  tests` (junto a `InMemoryRepo`/`RepoState`), y el resto son `*_tests.rs`/`/tests/`.
- `.lock().unwrap()` → 13 coincidencias, todas `*_tests.rs` o bloques `#[cfg(test)]`
  (`domain/record_transition.rs:496` pertenece a `mod loom_tests`, verificado con `outline`).
- Conclusión: la regla de `AGENTS.md` se cumple; el riesgo real no es `.expect()`, es el
  `if let Ok(..)` de la recomendación 3.

## Verificación ejecutada (comandos exactos)

- `codedb <WT> status` → `root` = este worktree, `head 23abe0f99761`, 2512 archivos indexados.
- `codedb <WT> word|search|read|outline` para cada evidencia citada arriba.
- `rustc --edition 2021 probe2.rs -o probe2 && ./probe2` → `try_update Ok: Ok(5)` /
  `try_update abort: Err(9)` / `final: 9`; `AtomicU8::update(AcqRel, Acquire, f)` compila y preserva
  el primer evento.
- `rustc --edition 2021 d4.rs -o d4 && ./d4` → `downgraded: 1` (`RwLockWriteGuard::downgrade`
  existe; es **función asociada**: `w.downgrade()` da `E0599` con "this is an associated function").
- `rustc --edition 2021 d5.rs -o d5 && ./d5` → `get_or_init: 7` / `wait: 7` (`OnceLock::wait`).
- `rustc --edition 2021 d2.rs` → `error[E0658]: use of unstable library feature 'generic_atomic'`
  (issue #130539).
- `rustc --edition 2021 d3.rs` → `error[E0658]: use of unstable library feature 'thread_raw'`
  (issue #97523).
- Directorio de pruebas: `/tmp/rd-async-probe.NmPUFj` (fuera del worktree; no se borró).

## Límites

- No se tocó código, `research/`, `MANIFEST.md` ni `SUMMARY.md`.
- Las fichas de 1.83 (carrera atómico/no-atómico), 1.91 (drop-live de coroutines), 1.97 (valores del
  `cfg`) y 1.99 (texto del invariante de `Pin::new_unchecked`) siguen con `confianza: media`/`baja`
  en el insumo; en los cuatro casos el árbol no tiene código afectado, así que el veredicto no
  depende de ese detalle.
