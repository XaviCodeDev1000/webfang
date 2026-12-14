# MANIFEST — Misión "Rust Delta" (webfang)

Estado de la investigación 1.81 → 1.100. Leyenda: `pendiente` · `en-curso` · `hecho`.
El orquestador es el único que escribe este archivo.

Raíz: `/home/xavi/Projects/Rust/webfang-worktrees/docs-rust-delta` (rama `docs/rust-delta`).
El repo principal no se toca: `git status` en `main` queda vacío.

## Contexto congelado (Fase 0)

| Dato | Valor | Fuente |
|---|---|---|
| `edition` | 2021 | `Cargo.toml` (`[workspace.package]`) |
| `rust-version` | 1.100 | `Cargo.toml` (`[workspace.package]`) |
| toolchain local | `rustc 1.100.0 (0ef1bc386 2026-11-09)` | `rustc -V` |
| base del worktree | `23abe0f9` (`main`) | `git rev-parse --short HEAD` |
| fuente primaria | `_raw/RELEASES.md` (944 973 bytes) | `gh api repos/rust-lang/rust/contents/RELEASES.md` |
| ventana recortada | `_raw/RELEASES-1.81-1.100.md` | sed sobre la copia cruda |
| secciones por versión | `_raw/versions/1.81.md` … `1.100.md` (20 archivos) | split por `^Version 1\.XX\.0` |
| briefs | `_raw/BRIEF.md`, `_raw/REVIEW-BRIEF.md`, `_raw/CODEMAP.md` | — |

Consecuencia: **MSRV ya está al día**. Toda la ventana 1.81→1.100 es adoptable sin subir
`rust-version`; la única decisión de plataforma abierta es **Edition 2024**.

## Matriz tema × versión

Investigación en `research/<tema>/<version>.md`; review en `review/<tema>/<version>.md`.

| versión | async | tipos-traits | std-coll | std-io | err-lints | tooling | ed2024 | comp-perf |
|---|---|---|---|---|---|---|---|---|
| 1.81 | hecho | hecho | hecho | hecho | hecho | hecho | hecho | hecho |
| 1.82 | hecho | hecho | hecho | hecho | hecho | hecho | hecho | hecho |
| 1.83 | hecho | hecho | hecho | hecho | hecho | hecho | hecho | hecho |
| 1.84 | hecho | hecho | hecho | hecho | hecho | hecho | hecho | hecho |
| 1.85 | hecho | hecho | hecho | hecho | hecho | hecho | hecho | hecho |
| 1.86 | hecho | hecho | hecho | hecho | hecho | hecho | hecho | hecho |
| 1.87 | hecho | hecho | hecho | hecho | hecho | hecho | hecho | hecho |
| 1.88 | hecho | hecho | hecho | hecho | hecho | hecho | hecho | hecho |
| 1.89 | hecho | hecho | hecho | hecho | hecho | hecho | hecho | hecho |
| 1.90 | hecho | hecho | hecho | hecho | hecho | hecho | hecho | hecho |
| 1.91 | hecho | hecho | hecho | hecho | hecho | hecho | hecho | hecho |
| 1.92 | hecho | hecho | hecho | hecho | hecho | hecho | hecho | hecho |
| 1.93 | hecho | hecho | hecho | hecho | hecho | hecho | hecho | hecho |
| 1.94 | hecho | hecho | hecho | hecho | hecho | hecho | hecho | hecho |
| 1.95 | hecho | hecho | hecho | hecho | hecho | hecho | hecho | hecho |
| 1.96 | hecho | hecho | hecho | hecho | hecho | hecho | hecho | hecho |
| 1.97 | hecho | hecho | hecho | hecho | hecho | hecho | hecho | hecho |
| 1.98 | hecho | hecho | hecho | hecho | hecho | hecho | hecho | hecho |
| 1.99 | hecho | hecho | hecho | hecho | hecho | hecho | hecho | hecho |
| 1.100 | hecho | hecho | hecho | hecho | hecho | hecho | hecho | hecho |

## Fases

| Fase | Estado | Nota |
|---|---|---|
| 0 · Preparación | hecho | worktree `docs-rust-delta`, contexto congelado, raw descargado una vez, 20 secciones, briefs, índice CodeDB |
| 1 · Investigación (8 agentes) | hecho | 168 archivos, 651 fichas en `research/<tema>/` |
| 2 · Review (8 agentes) | hecho | 8/8 temas, 168 archivos, 487 bloques de veredicto en `review/<tema>/` |
| 3 · Síntesis | hecho | `SUMMARY.md`: 21 ADOPTAR, 23 EVALUAR, 443 IGNORAR, top 10 y 8 issues candidatos |

## Log

- **L1** — Pedido original: investigar en paralelo las novedades de Rust 1.81→1.100 que `webfang`
  no aprovecha, evidencia `archivo:línea` del código real, fuentes primarias obligatorias, y
  escritura solo bajo `evidence/`.
- **L2** — Corrección de taxonomía: los temas pasan a `async-concurrencia`,
  `lenguaje-tipos-traits` (traits, genéricos, `async fn` en traits, const, pattern matching,
  lifetimes), `stdlib-iteradores-strings-colecciones`, `stdlib-io-red-fs-tiempo`,
  `errores-lints-unsafe`, `tooling-cargo-clippy-tests`, `edicion-2024-deprecaciones`. Decisión del
  orquestador: la lista es la taxonomía canónica y `rendimiento-compilador` se conserva (el usuario
  dijo "añade", no "reemplaza") → 8 temas.
- **L3** — El usuario exige aislamiento: todo el trabajo vive en el worktree `docs-rust-delta` y el
  repo principal queda sin un solo archivo sin trackear. Se descartó el intento anterior (Fase 1
  con taxonomía L1 interrumpida); su material queda en `_raw/_v0-archivo/` solo como trazabilidad.

- **L4** — Fase 1 cerrada: 8 investigadores, 20/20 versiones cada uno, 168 archivos y 651 fichas.
  Verificación empírica en 4 de 8 temas (snippets compilados/ejecutados con `rustc 1.100.0
  --edition 2021`, y en `edicion-2024-deprecaciones` comparando 2021 vs 2024); los otros 4
  contrastaron nombres y niveles contra el toolchain local (`clippy-driver -W help`,
  `rustc -W help`, `cargo --help`, docs locales). Dos discrepancias de release note detectadas
  (`BTreeMap::append` 1.93, `cargo fix --all-targets` 1.89) quedan declaradas, no resueltas a favor
  de la nota. Huecos declarados: Clippy 0.1.90 y rustfmt `style_edition`.

- **L5** — Fase 2 y 3 cerradas. 8 reviewers, 20/20 versiones cada uno, 487 bloques de veredicto.
  Hay **convergencia independiente** en dos defectos: `ErrorKind::NetworkDown` ausente en la
  clasificación de reintento (exit 3 en vez de 69) y `scripts/seed_publish.sh` roto por el layout de
  artefactos de cargo 1.100. Corregidos los recuentos de fichas que los investigadores autorreportaron
  (128 reales en `errores-lints-unsafe`, 136 en `lenguaje-tipos-traits`, 89 en `stdlib-iteradores`).
  Criterio adoptado: "compila en la MSRV" gana sobre "lo dice RELEASES.md".
