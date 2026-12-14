# MANIFEST — Misión "Rust Delta" (webfang)

Estado de la investigación 1.81 → 1.100. Leyenda de celda: `pendiente` · `research` (ficha de
investigación escrita, review pendiente) · `hecho` (investigación + review contra el código).
El orquestador es el único que escribe este archivo.

## Contexto congelado (Fase 0)

| Dato | Valor | Fuente |
|---|---|---|
| `edition` | 2021 | `Cargo.toml` (`[workspace.package]`) |
| `rust-version` | 1.100 | `Cargo.toml` (`[workspace.package]`) |
| `resolver` | 2 | `Cargo.toml` (`[workspace]`) |
| toolchain local | `rustc 1.100.0` | `rustc -V` |
| fuente primaria | `_raw/RELEASES.md` (copia de `rust-lang/rust/RELEASES.md`) | `gh api repos/rust-lang/rust/contents/RELEASES.md` |
| ventana recortada | `_raw/RELEASES-1.81-1.100.md` | sed sobre la copia cruda |
| secciones por versión | `_raw/versions/1.81.md` … `1.100.md` (20 archivos) | split por cabecera `^Version 1\.XX\.0` |
| briefs | `_raw/BRIEF.md`, `_raw/REVIEW-BRIEF.md`, `_raw/CODEMAP.md` | — |
| worktree | `webfang-worktrees/docs-rust-delta-evidence` (rama `docs/rust-delta-evidence`) | `main` queda sin cambios propios |

Consecuencia: **MSRV ya está al día**. Toda la ventana 1.81→1.100 es adoptable sin subir
`rust-version`; la única decisión de plataforma abierta es **Edition 2024**.

## Matriz tema × versión

Investigación (`research/<tema>/<version>.md`) y review (`review/<tema>/<version>.md`).

| versión | lenguaje-core | async-concurrencia | stdlib-apis | errores-seguridad-unsafe | tooling-cargo-clippy-msrv | rendimiento-compilador |
|---|---|---|---|---|---|---|
| 1.81 | research | research | research | research | research | pendiente |
| 1.82 | research | research | research | research | research | pendiente |
| 1.83 | research | research | research | research | research | pendiente |
| 1.84 | research | research | research | research | hecho | pendiente |
| 1.85 | hecho | research | research | research | research | pendiente |
| 1.86 | research | research | research | research | research | pendiente |
| 1.87 | research | research | hecho | research | research | pendiente |
| 1.88 | research | research | hecho | research | research | pendiente |
| 1.89 | research | research | hecho | research | research | pendiente |
| 1.90 | pendiente | research | research | research | pendiente | pendiente |
| 1.91 | pendiente | research | hecho | research | pendiente | pendiente |
| 1.92 | pendiente | research | pendiente | research | pendiente | pendiente |
| 1.93 | pendiente | research | pendiente | research | pendiente | pendiente |
| 1.94 | pendiente | research | pendiente | pendiente | pendiente | pendiente |
| 1.95 | pendiente | research | pendiente | pendiente | pendiente | pendiente |
| 1.96 | pendiente | research | pendiente | pendiente | pendiente | pendiente |
| 1.97 | pendiente | research | pendiente | pendiente | hecho | pendiente |
| 1.98 | pendiente | pendiente | pendiente | pendiente | pendiente | pendiente |
| 1.99 | pendiente | pendiente | hecho | pendiente | hecho | pendiente |
| 1.100 | pendiente | pendiente | pendiente | pendiente | hecho | hecho |

Celdas: 63 `research`/`hecho` de 120. Reviews: 11 de 120.

## Fases

| Fase | Estado | Nota |
|---|---|---|
| 0 · Preparación | hecho | contexto congelado, raw descargado una vez, 20 secciones por versión, briefs escritos |
| 1 · Investigación | en-curso | 88 fichas de versión (80/120 celdas de los 6 temas originales); faltan lenguaje 1.89→1.97; stdlib 1.92→1.98, 1.100; errores 1.94→1.97; rendimiento 1.81→1.99 |
| 2 · Review | en-curso | 11/120 celdas, todas contra CodeDB sobre el código real |
| 3 · Síntesis | en-curso | `SUMMARY.md` con el top 10 de la porción revisada; no extrapola al resto |

## Colisión de sesiones (reportada, sin limpiar)

Otra sesión escribe `evidence/rust-delta/` en `main` en paralelo (MANIFEST propio con leyenda
`migrando`, fichas 1.89/1.90/1.94/1.95/1.98 y `research/errores-seguridad-unsafe/_probe.md`).
No se tocó su trabajo. Las 18 fichas que escribió antes del split quedaron en este worktree
(async 1.92→1.97, errores 1.90→1.93, lenguaje 1.86→1.88, stdlib 1.86/1.90, tooling 1.86→1.88);
requiere reconciliación por el propietario.

Resolución del split: este árbol se publica en `evidence/rust-delta-evidence/`; `evidence/rust-delta/`
queda para la sesión que ya escribe esa ruta en `main`, así ambas entregas no se pisan.

## Temas

| tema | alcance |
|---|---|
| `lenguaje-core` | sintaxis, patrones, `let-else`, RPIT, `impl Trait`, closures, Edition 2024, inferencia |
| `async-concurrencia` | `async fn` en traits, `Send`/`Sync`, join/select, Tokio interop, `OnceLock`/atomics, `Mutex`/`RwLock` |
| `stdlib-apis` | colecciones, `String`/`&str`, iteradores, `Option`/`Result` combinatoria, `Path`, `time`, `net` |
| `errores-seguridad-unsafe` | `Error`/`thiserror`, `unsafe`, `repr`, `NonNull`, `CStr`, lints de seguridad, `deny`/`forbid` |
| `tooling-cargo-clippy-msrv` | cargo, rustfmt, clippy, lints nuevos, `rust-version`/`resolver`, perfiles, `cargo doc` |
| `rendimiento-compilador` | optimizaciones del compilador, codegen, PGO/BOLT, tiempos de build, `-Z` estabilizado |

Una novedad que cruce dos temas se documenta en el tema dominante y se referencia desde el otro.

## Cobertura por tema (ventana completa)

Siete cubos del prompt maestro. Cada uno tiene un `WINDOW.md` con las novedades de relevancia
alta/media y celdas por versión en la carpeta del tema: 75 celdas de 140.

| tema | celdas | carpeta de celdas |
|---|---|---|
| `async` | 20/20 | `research/async-concurrencia/` |
| `lenguaje` | 11/20 | `research/lenguaje-core/` |
| `iter/strings` | 3/20 | `research/stdlib-iteradores-strings-colecciones/` |
| `io/fs` | 3/20 | `research/stdlib-io-red-fs-tiempo/` |
| `errores/lints` | 16/20 | `research/errores-seguridad-unsafe/` |
| `tooling` | 20/20 | `research/tooling-cargo-clippy-msrv/` |
| `edición-2024` | 2/20 | `research/edicion-2024-deprecaciones/` |

Ventanas: `research/async-concurrencia/WINDOW.md`,
`research/lenguaje-tipos-traits/WINDOW.md`,
`research/stdlib-iteradores-strings-colecciones/WINDOW.md`,
`research/stdlib-io-red-fs-tiempo/WINDOW.md`,
`research/errores-lints-unsafe/WINDOW.md`,
`research/tooling-cargo-clippy-tests/WINDOW.md`,
`research/edicion-2024-deprecaciones/WINDOW.md`.

| versión | async | lenguaje | iter/strings | io/fs | errores/lints | tooling | edición-2024 |
|---|---|---|---|---|---|---|---|
| 1.81 | X | X | · | · | X | X | · |
| 1.82 | X | X | · | · | X | X | · |
| 1.83 | X | X | · | · | X | X | · |
| 1.84 | X | X | · | · | X | X | · |
| 1.85 | X | X | · | · | X | X | · |
| 1.86 | X | X | · | · | X | X | · |
| 1.87 | X | X | · | · | X | X | · |
| 1.88 | X | X | · | · | X | X | · |
| 1.89 | X | · | · | · | X | X | · |
| 1.90 | X | · | · | · | X | X | · |
| 1.91 | X | · | · | · | X | X | · |
| 1.92 | X | · | · | · | X | X | · |
| 1.93 | X | · | · | · | X | X | · |
| 1.94 | X | · | · | · | · | X | · |
| 1.95 | X | · | · | · | · | X | · |
| 1.96 | X | · | · | · | · | X | · |
| 1.97 | X | · | · | · | · | X | · |
| 1.98 | X | X | X | X | X | X | · |
| 1.99 | X | X | X | X | X | X | X |
| 1.100 | X | X | X | X | X | X | X |

`X` = ficha por versión; `·` = sin novedades propias de ese tema en esa versión (lo relevante
vive en el `WINDOW.md` o en otro cubo).
