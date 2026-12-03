# SUMMARY — Rust Delta (1.81 → 1.100) para webfang

Síntesis de la Fase 3 sobre las celdas investigadas y revisadas. Orden: impacto × esfuerzo.
Contexto: `edition = "2021"`, `rust-version = 1.100`, toolchain local 1.100.0 → **toda la
ventana es adoptable sin subir MSRV**; el único salto de plataforma es Edition 2024.

| # | Novedad | Ver. | Veredicto | Esf. | Riesgo | Evidencia |
|---|---|---|---|---|---|---|
| 1 | `String::from_utf8_lossy_owned` | 1.99 | ADOPTAR | S | bajo | `infrastructure/bridge.rs:136` |
| 2 | `str::floor_char_boundary` | 1.91 | ADOPTAR | S | bajo | `adapters/url_path.rs:42` |
| 3 | `File::lock` y retirar `fs2` | 1.89 | ADOPTAR | S | medio | `export/record_store_file.rs:154`, `Cargo.toml:152` |
| 4 | `resolver = "3"` (MSRV-aware) | 1.84 | ADOPTAR | S | bajo | `Cargo.toml:2` |
| 5 | `Duration::from_mins` | 1.91 | ADOPTAR | S | bajo | `domain/error/resolution.rs:36` |
| 6 | Async closures (sin `Box::pin`) | 1.85 | EVALUAR | M | medio | `pipeline/stages/clean.rs:50` |
| 7 | `[lints.cargo]` unused deps | 1.100 | EVALUAR | S | bajo | `Cargo.toml` sin `[lints.cargo]` |
| 8 | `build.warnings = "deny"` | 1.97 | EVALUAR | S | medio | `.github/workflows/ci.yml:1559` |
| 9 | `-Cprofile-sample-use` (SPGO) | 1.100 | EVALUAR | L | medio | sin PGO/BOLT hoy |
| 10 | Edition 2024 | 1.85 | EVALUAR | L | alto | `Cargo.toml:15` |

## Ya adoptado (no repetir)
- `uN::is_multiple_of` (1.87): `engine/checkpoint.rs:274`, `persistence/sqlite/blob.rs:37`.
- `<[T]>::as_chunks` (1.88): `persistence/sqlite/blob.rs:43`.
- `LazyLock`/`OnceLock` (1.80/1.70) y `let … else` (1.65): estado moderno, no recomendar migrar.

## Candidatos a issue (alcance acotado)
1. **Body decode sin copia** — `bridge.rs` y los sitios con `Vec<u8>` propio; 1 archivo + tests
   de `dispatch_resource`. Riesgo: propiedad del buffer.
2. **Recorte UTF-8 con std** — `adapters/url_path.rs`; borra 6 líneas y `unwrap_or`. Tests de
   nombres multibyte (`binary_utils.rs`) como red.
3. **Retirar `fs2`** — `record_store_file.rs`, `vector_exporter.rs`, `Cargo.toml`; cierra una
   dependencia sin mantenimiento. Requiere test de exclusión entre procesos.
4. **`resolver = "3"`** — una línea + revisión del `Cargo.lock`; prerrequisito de Edition 2024.
5. **Lints de Cargo** — `[lints.cargo] unused_dependencies`, después de (3); dependencia a
   dependencia.

## Fuera de alcance o sin código afectado
`io::pipe`, `OsStr::display`, `TryFrom<Vec<u8>> for String`, `Cell::update`, `select_unpredictable`,
`Result::flatten`, `NonNull`/`leak`, `strict_*`, `add_extension`, `set_times`, `into_parts`,
`LocalKey::update`, perfiles `debug`, lockfile-path, mangling v0 (a vigilar), SPGO sin medición.
Motivo y evidencia en `review/<tema>/<version>.md` (veredicto `IGNORAR`).

## Cobertura y límites
Revisadas 11 celdas tema×versión de 120 (fichas en `review/`). Investigadas 63 de 120
(`research/`). **No cubierto todavía:** async-concurrencia 1.92→1.100, lenguaje-core
1.86→1.100 (salvo 1.85), stdlib-apis 1.86/1.90/1.92→1.98/1.100, errores-seguridad-unsafe
1.90→1.100, tooling 1.86→1.96, rendimiento-compilador 1.81→1.99. Las recomendaciones de esta
tabla son las verificadas contra el código; no se extrapolan al resto de la ventana.

## Cubos temáticos completos (1.81 → 1.100)

Los siete temas del prompt maestro tienen archivo de ventana con las novedades de relevancia
alta/media, citando las fichas por versión cuando ya existían:
`async-concurrencia`, `lenguaje-tipos-traits`, `stdlib-iteradores-strings-colecciones`,
`stdlib-io-red-fs-tiempo`, `errores-lints-unsafe`, `tooling-cargo-clippy-tests` y
`edicion-2024-deprecaciones` (`research/<tema>/WINDOW.md`).
