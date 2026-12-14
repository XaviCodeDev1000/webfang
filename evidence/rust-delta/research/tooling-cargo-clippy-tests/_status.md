# Estado — tema `tooling-cargo-clippy-tests`

Ventana 1.81 → 1.100 (20 versiones). Todas las versiones de `_raw/versions/*.md` leídas completas, una
por una. **105 fichas** en total.

## Estado por versión

| versión | fecha | fichas | estado |
|---|---|---|---|
| 1.81 | 2024-09-05 | 6 | completo |
| 1.82 | 2024-10-17 | 2 | completo (versión pobre en este tema) |
| 1.83 | 2024-11-28 | 7 | completo |
| 1.84 | 2025-01-09 | 6 | completo |
| 1.85 | 2025-02-20 | 5 | completo |
| 1.86 | 2025-04-03 | 5 | completo |
| 1.87 | 2025-05-15 | 4 | completo |
| 1.88 | 2025-06-26 | 6 | completo |
| 1.89 | 2025-08-07 | 5 | completo |
| 1.90 | 2025-09-18 | 4 | completo, con hueco declarado en Clippy 0.1.90 |
| 1.91 | 2025-10-30 | 6 | completo |
| 1.92 | 2025-12-11 | 3 | completo |
| 1.93 | 2026-01-22 | 7 | completo |
| 1.94 | 2026-03-05 | 6 | completo |
| 1.95 | 2026-04-16 | 5 | completo (sin cambios de cargo en RELEASES.md) |
| 1.96 | 2026-05-28 | 5 | completo |
| 1.97 | 2026-07-09 | 6 | completo |
| 1.98 | 2026-08-20 | 3 | completo (sin cambios de cargo en RELEASES.md) |
| 1.99 | 2026-10-01 | 7 | completo |
| 1.100 | 2026-11-12 | 7 | completo — **versión del MSRV/toolchain del repo** |

## Top 5 para un crawler/scraper async con MSRV declarado y CI estricto

1. **`[lints.cargo]` + `cargo::unused_dependencies` / `unused_workspace_dependencies` / `missing_lints_inheritance`** (1.100).
   Cierra el cerco sobre el manifiesto —la tercera capa después de `[lints.rust]` y `[lints.clippy]`— y
   detecta entradas muertas del `[workspace.dependencies]`, que en este repo es enorme.
2. **Cooldowns de publicación de dependencias** (1.100, RFC 3923): `registry.global-min-publish-age`
   + `resolver.incompatible-publish-age = "deny"`. Convierte el lockfile en cuarentena real frente a
   una versión comprometida publicada hace horas.
3. **Resolver MSRV-aware** (1.84): `resolver.incompatible-rust-versions = "fallback"` funciona **aunque
   el workspace siga en `resolver = "2"`**; evita que un `cargo update` meta una dependencia que exige
   más que el `rust-version = "1.100"` declarado.
4. **Nuevo layout de artefactos intermedios del build** (1.100): rompe cualquier script que camine
   `target/` para localizar artefactos; la vía soportada son los JSON messages. Impacto directo en los
   scripts de cache/higiene y en el modelo de `CARGO_TARGET_DIR` por worktree.
5. **`build.warnings = "deny"`** (1.97) y la **desactivación de incremental en CI** (1.99, detectado por
   `CI`): dos defaults de cargo que cambian el enforcement y los tiempos del gate sin tocar una línea de
   código. El hermano de `build.warnings` es el perfil built-in `debug` (1.99), que absorbe el futuro
   cambio de default de `dev`.

Mención aparte, porque rompe builds y no es una recomendación sino un riesgo: los **renombres y
eliminaciones de lints de Clippy** dentro de la ventana (1.86 `double_neg` → `double_negations` de
rustc; 1.92 `unchecked_duration_subtraction` → `unchecked_time_subtraction`; 1.89 eliminación de los
cuatro `transmute_*`; 1.91 `string_to_string`; 1.93 `needless_if`→`needless_ifs` y
`empty_enum`→`empty_enums`). Cualquier `-W`/`allow`/`clippy.toml` que nombre el nombre viejo produce
"unknown lint" y, con `-D warnings`, falla el build.

## Método de verificación

- **Fuente primaria**: `_raw/versions/*.md` (copia cruda de `rust-lang/rust` `RELEASES.md`), leída
  completa por versión.
- **Nombres y niveles de lints de Clippy**: verificados contra el toolchain instalado 1.100
  (`clippy-driver -W help`, 842 entradas clippy con nivel default). Ningún lint de las fichas se
  escribió sin aparecer en ese listado. La *versión de introducción* de cada lint viene del CHANGELOG de
  `rust-lang/rust-clippy` consultado vía DeepWiki, y por eso las fichas de Clippy llevan
  `confianza: media` cuando el grupo (más allá del nivel) no quedó confirmado.
- **Claves y flags de cargo**: verificados contra el **cargo book y `cargo --help` del toolchain 1.100**
  (`build.warnings`, `resolver.incompatible-rust-versions`, `resolver.lockfile-path`,
  `registry.global-min-publish-age`, `resolver.incompatible-publish-age`, `[lints.cargo]` y su lista de
  lints, `cargo package --exclude-lockfile`, `CARGO_BIN_EXE_<name>`). Esto corrigió un dato secundario
  erróneo: `--exclude-lockfile` **excluye** el lockfile del paquete (`cargo package --help`), no lo
  verifica.
- **Contexto del repo (solo lectura de configuración, no de código)**: `Cargo.toml`
  (`rust-version = "1.100"`, `resolver = "2"`, `edition = "2021"`, `[workspace.lints.*]`, perfiles
  `dev`/`release`/`bench`/`core`), `rust-toolchain.toml` (1.100.0), `clippy.toml`
  (`disallowed-types`/`disallowed-methods`, umbrales de complejidad), `rustfmt.toml` (solo opciones
  estables), `.cargo/config.toml` (aliases, sin `[profile]`), `.config/nextest.toml`, y el gate de docs
  con `RUSTDOCFLAGS=-D warnings`.

## Huecos y límites conocidos

- **Clippy 0.1.90**: no aparece en RELEASES.md ni en la copia del CHANGELOG a la que se pudo acceder; la
  ficha de 1.90 lo declara y no se inventó nada. Verifica en `rust-lang/rust` RELEASES.md.
- **rustfmt**: la ventana solo aporta dos datos (1.86 atributos internos, 1.98 módulos en
  `cfg_select!`). Las opciones de rustfmt (`style_edition`, `version`/`unstable_features`) **no viajan
  en RELEASES.md**: no hay evidencia primaria en esta fuente, y el book de rustfmt no está instalado en
  el toolchain local, así que no se afirma nada sobre ellas.
- **`resolver.incompatible-rust-versions` con `resolver = "2"`**: confirmado por fuente secundaria
  (implementación de cargo), no por la página de referencia; queda `confianza: media` en la ficha.
- Fichas con `confianza: media` además de las anteriores: grupo de varios lints de Clippy (el nivel
  `warn`/`deny` sí está verificado) y el conjunto exacto de caracteres de `escape_debug` (1.100).
- Todo lo posterior a 1.100 o nightly/`-Z` se descartó como no adoptable sin ranura de MSRV.
