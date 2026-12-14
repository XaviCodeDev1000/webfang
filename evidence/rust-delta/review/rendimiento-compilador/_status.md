# Estado — review `rendimiento-compilador` (Fase 2)

Ventana: 1.81 → 1.100. Insumo: `research/rendimiento-compilador/` (20 archivos de versión, **61
fichas**). Salida: 20 archivos `review/rendimiento-compilador/1.81.md … 1.100.md`.

**Método.** Prohibición de CLI clásica sobre `.rs` respetada: todo el código se consultó con
`codedb <raíz-absoluta> word|search|read|outline`. `rg`/`sed` se usaron sólo sobre configuración
(`Cargo.toml`, `.cargo/config.toml`, `justfile`, `mise.toml`, `.github/workflows/`, `scripts/`,
`rust-toolchain.toml`, `AGENTS.md`) y sobre `evidence/`. **Ninguna cifra de speedup propia**: no se
midió con builds (un build en frío implica BoringSSL y no está autorizado). La única cifra citada es
la de la nota primaria de 1.86 (PR #133807, "up to 30% faster" del compilador AArch64), marcada como
precedente ajeno.

## Recuento

| veredicto | fichas | bloques |
|---|---|---|
| ADOPTAR | 0 | **2** (hallazgos propios de config, no vienen de `RELEASES.md`) |
| EVALUAR | 5 | 5 |
| IGNORAR | 56 | 56 |
| **total** | **61** | **63** |

Los dos ADOPTAR son hallazgos de config que la investigación no cubría (el tema se juega en
`Cargo.toml`/CI, no en `.rs`): `1.86.md` (perfil de release duplicado en `release.yml:50-51`) y
`1.100.md` (layout de artefactos de cargo 1.100 vs `scripts/seed_publish.sh`). El segundo tiene dueño
en `review/tooling-cargo-clippy-tests/1.100.md`; acá se aporta la evidencia verificada y el ángulo de
este tema (el seed es el mecanismo de build en frío).

## Las seis verificaciones pedidas

1. **Perfiles reales.** `[profile.dev]` `opt-level = 0` + `[profile.dev.package."*"] opt-level = 0`
   (`Cargo.toml:206-228`, con la medición de #1952 escrita en el propio manifiesto: 251,1 s → 99,2 s
   en frío); `[profile.release]` `opt-level = 3`, `lto = "fat"`, `codegen-units = 1`, `strip = true`,
   unwind por correctitud (`Cargo.toml:230-237`); `[profile.bench]` hereda release con
   `debug = "line-tables-only"` (`:239-262`); `[profile.core]` `opt-level = "z"` (`:264-269`).
   `-O` = `opt-level=3` (1.86) **no toca cargo** y afecta a una sola invocación directa de `rustc -O`
   en todo el repo: `scripts/test_ci_plan.sh:16` (binario std-only de planificación de CI). El perfil
   built-in `debug` de 1.99 es irrelevante acá: nadie pasa `--profile debug` (los `--profile dev|
   agent|ci` de `justfile:33,40,47,51,114,248,257` son perfiles de **nextest**, `.config/nextest.toml`)
   y, cuando cargo mueva el default de `dev`, este repo no se entera porque ya declara `debug`
   explícito.
2. **`lld` en CI: no hay ningún flag, y no queda nada redundante.** Cero `lld`/`fuse-ld`/`-C linker`/
   `link-arg`/`mold` en `justfile`, `.cargo/config.toml`, `mise.toml`, `scripts/*.sh` y
   `.github/workflows/*.yml`. Las 24 entradas `runs-on: ubuntu-latest` de `.github/workflows/ci.yml`
   heredan `rust-lld` desde 1.90 sin tocar nada; el único linker explícito es el del cross a aarch64
   (`.github/workflows/release.yml:273`), que sigue haciendo falta por `btls-sys`/CMake.
3. **Margen para `-Cprofile-sample-use` (1.100, estable): sí, y es la palanca más grande de la
   ventana.** Cero infraestructura de profiling hoy (`perf`/`samply`/`pprof`/`llvm-profgen`: cero
   apariciones). El instrumento existe pero **no tiene baseline**: `benches/BASELINES.md:1-16` está en
   `_pending`. Experimento E1 en `1.100.md`.
4. **Parseo/decodificación de texto caliente: no hay superficie propia.** El escaneo de cuerpos va por
   `aho-corasick` (`crates/webfang_core/src/infrastructure/http/waf_engine/signatures.rs:426`,
   `WAF_AC`), que ya vectoriza; los `.contains(` que hay en `crates/` son asserts de tests y chequeos
   de mensajes. `cold_path` no tiene tradición donde apoyarse (cero `#[cold]`, cero
   `#[inline(never)]` en `crates/`) y el camino de error del fetch corre una vez por request. Además
   no hay lane Linux aarch64: el CI es x86_64 salvo la matriz `[windows-latest, macos-latest]`
   (`.github/workflows/ci.yml:1921`) → el `str::contains` vectorizado de 1.95 no cambia nada acá.
5. **Especialización de `Copy` (1.93): riesgo real pero opaco.** La nota no nombra qué APIs cambian de
   `memcpy` a `Clone::clone`, así que no se puede auditar el código contra una lista. Medible sólo con
   A/B de las 10 suites de criterion (experimento E2), que hoy no tiene baseline contra el cual
   comparar.
6. **`scripts/seed_publish.sh`: verificado roto con cargo 1.100.0, y por una razón que el propio seed
   ya había previsto.** Sobre un target real de este toolchain, `debug/` contiene sólo `build/` e
   `incremental/`; las unidades viven en `debug/build/<pkg>/<hash>/{fingerprint,out}`. El script busca
   `.fingerprint/` (`:301`, `:308`, `:326-329`) y `deps/` (`:348-350`, `:360`, `:400`) → ninguna
   publicación de seed puede completarse. `scripts/seed_target.sh:88-103` documenta que `build-dir` se
   rechaza porque su layout es interno: el layout que el seed se negó a modelar es ahora el default.
   La raíz del target conserva `CACHEDIR.TAG` y `.rustc_info.json`, y los `.o` de BoringSSL siguen
   visibles bajo `find -name '*.o'` (844 en el árbol inspeccionado): el resto del mecanismo sobrevive.

## Top 5 recomendaciones

| # | veredicto | dónde | qué |
|---|---|---|---|
| 1 | EVALUAR | `review/rendimiento-compilador/1.100.md` (sección `-C profile-sample-use`) | PGO por muestreo estable: experimento E1 (perfilar el binario sin `strip`, comparar criterion A/B en la misma sesión, base `23abe0f9`). Es la única palanca de runtime sin tocar código. |
| 2 | ADOPTAR | `review/rendimiento-compilador/1.100.md` (hallazgo de config) + `scripts/seed_publish.sh:294-329` | Resolver artefactos por `cargo --message-format=json` en vez de recorrer `target/`; mientras tanto, adaptar `resolve_profile_dir`/prune al layout `build/<pkg>/<hash>/` y arreglar los fixtures que fabrican el layout viejo. Dueño: `tooling-cargo-clippy-tests`. |
| 3 | ADOPTAR | `review/rendimiento-compilador/1.86.md` + `.github/workflows/release.yml:50-51` | Borrar `CARGO_PROFILE_RELEASE_LTO`/`CARGO_PROFILE_RELEASE_CODEGEN_UNITS`: duplican `Cargo.toml:232-233` y, como el env gana, cualquier cambio futuro del perfil en el manifiesto no llega al binario publicado. |
| 4 | EVALUAR | `review/rendimiento-compilador/1.93.md` | Fin de la especialización de `Copy` en std: A/B de `benches/*.rs` con 1.92.0 vs 1.100.0 sobre el mismo commit (experimento E2). Requiere instalar un toolchain: autorización previa. |
| 5 | EVALUAR | `review/rendimiento-compilador/1.89.md` | Frame pointers por defecto en aarch64/Apple: los dos artefactos aarch64 (`release.yml:66-67`) ya los llevan. Decidir si se aceptan (backtraces) o se paga `-Cforce-frame-pointers=no`; sólo el tamaño es medible en esta máquina (E3). |

Secundario, si se abre un lote de build: `1.88.md` (`-Cdwarf-version`, experimento E4) — es la única
otra variable de tiempo de build con una decisión pendiente, y es barata de medir junto con E1.

## Experimentos propuestos (ninguno ejecutado)

- **E1 — PGO por muestreo (1.100).** Base `23abe0f9`. Build `--release` con el perfil real
  (`lto="fat"`, `codegen-units=1`) y `CARGO_PROFILE_RELEASE_STRIP=false`; carga = suites de
  `benches/` + replay de fixtures con wiremock (nunca red real); `perf record -F 999` →
  `llvm-profgen --perfdata --binary → sample.prof`; recompilar con
  `RUSTFLAGS="-Cprofile-sample-use=sample.prof"`; comparar medias de criterion A/B en la misma
  sesión/máquina + tamaño del binario. Medir: media de criterion por bench, wall clock de la corrida
  de fixtures, tamaño. Comparar: PGO vs sin PGO (el mismo commit), no contra `BASELINES.md` (vacío).
- **E2 — especialización de `Copy` (1.93).** Instalar 1.92.0 en un directorio de scratch y construir
  las 10 suites de criterion dos veces sobre `23abe0f9` (1.92.0 vs 1.100.0), misma máquina y sesión;
  comparar medias por bench. Medir: media e intervalo de criterion. Comparar: toolchain vs toolchain.
- **E3 — frame pointers (1.89).** Cross-build del artefacto aarch64 con y sin
  `-Cforce-frame-pointers=no`; medir **sólo tamaño** (el binario no corre en x86_64). Una medición de
  runtime requiere hardware arm64, que hoy no está en el CI.
- **E4 — `-Cdwarf-version` (1.88).** Build dev y bench en frío con `-Cdwarf-version=4` vs default;
  medir wall time y tamaño del target. Es la variable más ruidosa de las cuatro: sólo moverla a
  config si el delta supera el ruido de la máquina.

## Notas de disciplina

- Ninguna recomendación propone subir MSRV: toda la ventana es ≤ 1.100 = toolchain local
  (`rust-toolchain.toml:6`, `Cargo.toml:16`). No hay `-Z` propuesto.
- No se recomienda `-C target-cpu=native` en nada que se publique (flota heterogénea; 1.84 advierte
  por desajustes de ABI) y no se recomienda `panic = "abort"` (`Cargo.toml:234-237`, #1219).
- Los `ADOPTAR` son de config/CI: son recomendaciones al orquestador, no cambios aplicados. Esta fase
  sólo escribe en `review/rendimiento-compilador/`.
