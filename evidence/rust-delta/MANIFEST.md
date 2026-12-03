# MANIFEST — Misión "Rust Delta" (webfang)

Estado de la investigación 1.81 → 1.100. Leyenda: `pendiente` · `en-curso` · `migrando` (el
contenido existe bajo el nombre viejo y se está redistribuyendo) · `hecho`.
El orquestador es el único que escribe este archivo.

## Contexto congelado (Fase 0)

| Dato | Valor | Fuente |
|---|---|---|
| `edition` | 2021 | `Cargo.toml` (`[workspace.package]`) |
| `rust-version` | 1.100 | `Cargo.toml` (`[workspace.package]`) |
| toolchain local | `rustc 1.100.0 (0ef1bc386 2026-11-09)` | `rustc -V` |
| fuente primaria | `_raw/RELEASES.md` (copia cruda de `rust-lang/rust/RELEASES.md`, 944 973 bytes) | `gh api repos/rust-lang/rust/contents/RELEASES.md` |
| ventana recortada | `_raw/RELEASES-1.81-1.100.md` (216 860 bytes) | sed sobre la copia cruda |
| secciones por versión | `_raw/versions/1.81.md` … `1.100.md` (20 archivos) | split por cabecera `^Version 1\.XX\.0` |
| brief | `_raw/BRIEF.md` · review: `_raw/REVIEW-BRIEF.md` · mapa: `_raw/CODEMAP.md` | — |

Consecuencia: **MSRV ya está al día**. Toda la ventana 1.81→1.100 es adoptable sin subir
`rust-version`; la única decisión de plataforma abierta es **Edition 2024**.

## Taxonomía vigente (8 temas, tras la corrección L2)

| código | tema | alcance |
|---|---|---|
| `async` | `async-concurrencia` | async runtime-facing: `Send`/`Sync`, `Future`/`Waker`, cancelación, `OnceLock`/`LazyLock`/locks/atómicos, interop Tokio. `async fn` en traits se documenta en `tipos-traits` y se referencia acá. |
| `tipos-traits` | `lenguaje-tipos-traits` | traits, genéricos, `const` (incl. const generics/const fn), pattern matching, lifetimes, `impl Trait`/RPIT, closures e inferencia |
| `std-coll` | `stdlib-iteradores-strings-colecciones` | iteradores y adaptadores, `String`/`&str`/`char`, `Vec`, `HashMap`, `BTreeMap`, `VecDeque`, `BinaryHeap` |
| `std-io` | `stdlib-io-red-fs-tiempo` | `std::io`, buffers, `std::net` e IP, `Path`/`OsStr`/fs, `std::time`/`Duration`/`Instant`, `std::env` |
| `err-lints` | `errores-lints-unsafe` | `Error`/`thiserror`/`?`, panics, `unsafe`, `NonNull`/`CStr`/`MaybeUninit`/`offset_of!`, lints de seguridad y soundness |
| `tooling` | `tooling-cargo-clippy-tests` | cargo, rustfmt, clippy, `[lints]`, rustdoc, MSRV-aware resolver, y **tests** (nextest, doctests, snapshots) |
| `ed2024` | `edicion-2024-deprecaciones` | Edition 2024 y sus migraciones (`gen`, `unsafe_op_in_unsafe_fn`, `RPIT` capture, tail-expr drop order), deprecaciones y `#[expect]` |
| `comp-perf` | `rendimiento-compilador` | tiempos de build, front-end paralelo, LTO/PGO/BOLT, codegen, y perf en runtime de std. Se conserva por la lectura "añadir": no estaba en la lista nueva pero ya estaba en curso. |

### Mapa de migración respecto de la taxonomía original (L1)

| tema original | destino |
|---|---|
| `lenguaje-core` | se parte en `tipos-traits` + `ed2024`; el original queda archivado en `research/_v0/` |
| `stdlib-apis` | se parte en `std-coll` + `std-io`; el original queda archivado en `research/_v0/` |
| `errores-seguridad-unsafe` | renombrado a `err-lints` (+ faceta de lints) |
| `tooling-cargo-clippy-msrv` | renombrado a `tooling` (+ faceta de tests) |
| `async-concurrencia` | sin cambios |
| `rendimiento-compilador` | sin cambios (tema conservado) |

## Matriz tema × versión

Investigación en `research/<tema>/<version>.md`; review en `review/<tema>/<version>.md`.

| versión | async | tipos-traits | std-coll | std-io | err-lints | tooling | ed2024 | comp-perf |
|---|---|---|---|---|---|---|---|---|
| 1.81 | en-curso | migrando | migrando | migrando | migrando | migrando | pendiente | en-curso |
| 1.82 | en-curso | migrando | migrando | migrando | migrando | migrando | pendiente | en-curso |
| 1.83 | en-curso | migrando | migrando | migrando | migrando | migrando | pendiente | en-curso |
| 1.84 | en-curso | migrando | migrando | migrando | migrando | migrando | pendiente | en-curso |
| 1.85 | en-curso | migrando | migrando | migrando | migrando | migrando | pendiente | en-curso |
| 1.86 | en-curso | migrando | migrando | migrando | migrando | migrando | pendiente | en-curso |
| 1.87 | en-curso | migrando | migrando | migrando | migrando | migrando | pendiente | en-curso |
| 1.88 | en-curso | migrando | migrando | migrando | migrando | migrando | pendiente | en-curso |
| 1.89 | en-curso | migrando | migrando | migrando | migrando | migrando | pendiente | en-curso |
| 1.90 | en-curso | migrando | migrando | migrando | migrando | migrando | pendiente | en-curso |
| 1.91 | en-curso | migrando | migrando | migrando | migrando | migrando | pendiente | en-curso |
| 1.92 | en-curso | migrando | migrando | migrando | migrando | migrando | pendiente | en-curso |
| 1.93 | en-curso | migrando | migrando | migrando | migrando | migrando | pendiente | en-curso |
| 1.94 | en-curso | migrando | migrando | migrando | migrando | migrando | pendiente | en-curso |
| 1.95 | en-curso | migrando | migrando | migrando | migrando | migrando | pendiente | en-curso |
| 1.96 | en-curso | migrando | migrando | migrando | migrando | migrando | pendiente | en-curso |
| 1.97 | en-curso | migrando | migrando | migrando | migrando | migrando | pendiente | en-curso |
| 1.98 | en-curso | migrando | migrando | migrando | migrando | migrando | pendiente | en-curso |
| 1.99 | en-curso | migrando | migrando | migrando | migrando | migrando | pendiente | en-curso |
| 1.100 | en-curso | migrando | migrando | migrando | migrando | migrando | pendiente | en-curso |

## Fases

| Fase | Estado | Nota |
|---|---|---|
| 0 · Preparación | hecho | contexto congelado, raw descargado una vez, 20 secciones por versión, briefs y mapa |
| 1 · Investigación (6 agentes, taxonomía L1) | en-curso | `research/<tema>/` |
| 1.5 · Retaxonomía (6 agentes, taxonomía L2) | pendiente | parte/renombra a los 8 temas vigentes y rellena las facetas nuevas (`const`, `tests`, deprecaciones) |
| 2 · Review (8 agentes) | pendiente | `review/<tema>/` |
| 3 · Síntesis | pendiente | `SUMMARY.md` |

## Log

- **L1** — Pedido original: investigar en paralelo las novedades de Rust 1.81→1.100 no
  aprovechadas por `webfang`, con 6 temas (`lenguaje-core`, `async-concurrencia`,
  `stdlib-apis`, `errores-seguridad-unsafe`, `tooling-cargo-clippy-msrv`,
  `rendimiento-compilador`), evidencia `archivo:línea` del código real, fuentes primarias
  obligatorias, y escritura solo bajo `evidence/`.
- **L2** — Corrección del usuario sobre la taxonomía: los temas pasan a ser
  `async-concurrencia`, `lenguaje-tipos-traits` (traits, genéricos, `async fn` en traits, const,
  pattern matching, lifetimes), `stdlib-iteradores-strings-colecciones`,
  `stdlib-io-red-fs-tiempo`, `errores-lints-unsafe`, `tooling-cargo-clippy-tests`,
  `edicion-2024-deprecaciones`. Decisión del orquestador: la lista es la taxonomía canónica de
  trabajo y `rendimiento-compilador` se conserva (el usuario dijo "añade", no "reemplaza"), así
  que quedan 8 temas.
