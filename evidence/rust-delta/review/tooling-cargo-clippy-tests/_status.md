# Estado — revisión del tema `tooling-cargo-clippy-tests`

Fase 2 (review) cerrada: **20/20 versiones revisadas** (1.81 → 1.100), **105 veredictos** sobre las
105 fichas de `research/tooling-cargo-clippy-tests/` (una recomendación por ficha, sin huecos ni
fichas partidas).

## Recuento

| veredicto | total |
|---|---|
| ADOPTAR | 3 |
| EVALUAR | 8 |
| IGNORAR | 94 |

| versión | A | E | I | notas |
|---|---|---|---|---|
| 1.81 | 0 | 0 | 6 | packaging/lints; todo ya en vigor por el pin |
| 1.82 | 0 | 0 | 2 | `cargo info`, un lint allow que no se enciende |
| 1.83 | 0 | 0 | 7 | `missing_docs` bajo `--test` ya absorbido (`webfang_benchmark`) |
| 1.84 | 0 | 2 | 4 | **resolver MSRV-aware**: único hueco real de config del tema |
| 1.85 | 0 | 0 | 5 | build script propio mínimo; sin cfgs nuevos |
| 1.86 | 0 | 0 | 5 | el renombre de `double_neg` NO muerde (riesgo transversal descartado) |
| 1.87 | 0 | 0 | 4 | sólo lints ya vigentes |
| 1.88 | 0 | 0 | 6 | nextest: `--nocapture` y `#[bench]` no aplican |
| 1.89 | 0 | 0 | 5 | sin autofix ni doctests cruzados |
| 1.90 | 0 | 0 | 4 | no hay publicación a registry |
| 1.91 | 1 | 0 | 5 | **el movimiento de grupo habilita la adopción** del ratchet |
| 1.92 | 0 | 0 | 3 | renombre de lint sin sitios |
| 1.93 | 0 | 0 | 7 | rustdoc/cargo sin usos |
| 1.94 | 0 | 0 | 6 | `CARGO_BIN_EXE` ya se lee en runtime |
| 1.95 | 0 | 1 | 4 | `disallowed_fields`: palanca disponible, sin candidato |
| 1.96 | 0 | 1 | 4 | `rustdocflags` en config vs. literal del guard canónico |
| 1.97 | 0 | 2 | 4 | **`build.warnings`**: red de seguridad, no reemplazo |
| 1.98 | 0 | 0 | 3 | corpus de snapshots sin caracteres afectados |
| 1.99 | 0 | 1 | 6 | perfil `debug` vs. `[profile.dev]` ya fijado |
| 1.100 | 2 | 1 | 4 | **layout de artefactos** y **`[lints.cargo]`**; cooldowns a decidir |

## Top 5

1. **El layout de artefactos de 1.100 rompe `scripts/seed_publish.sh`** — ADOPTAR, esfuerzo M,
   riesgo medio. Evidencia: `_raw/versions/1.100.md:108` + verificación empírica con cargo 1.100.0
   (no existe `target/debug/.fingerprint` ni `target/debug/deps`; los intermedios viven en
   `target/debug/build/<pkg>/<hash>/{fingerprint,out}`) contra `scripts/seed_publish.sh:301`,
   `:308`, `:328-329`, `:348-351`, `:360`. Los guards están verdes porque fabrican el layout
   viejo (`scripts/test_seed_publish_atomicity.sh:79-80`, `scripts/test_seed_clone_modes.sh:67`,
   `scripts/test_seed_partial_clone.sh:56`). Ficha: `1.100.md`.
2. **`[lints.cargo]` + 7 entradas muertas de `[workspace.dependencies]`** — ADOPTAR, S, bajo.
   Evidencia: `Cargo.toml:188-204` (no hay `[lints.cargo]`), 83 entradas en `:22-186` y **7 sin
   consumidor**: `:27` `webfang_mcp`, `:28` `webfang_cli`, `:94` `crossbeam-channel`, `:113`
   `unicode-segmentation`, `:114` `smallvec`, `:115` `wide`, `:131` `nonzero_ext`; verificado
   en cargo 1.100.0 que el lint las denuncia con `error: unused workspace dependency`. Ficha:
   `1.100.md`.
3. **`clippy::cognitive_complexity` y `clippy::too_many_lines` a `[workspace.lints.clippy]`** —
   ADOPTAR, S, bajo. Evidencia: `clippy-driver -W help` 1.100 (ambos `allow`: `restriction` y
   `pedantic`, fuera de `clippy::all`), `clippy.toml:13-14` (umbrales), y los **9** sitios que hoy
   repiten los `-W`: `scripts/ci_fast_gate.sh:1290,1312,1357`, `.github/workflows/ci.yml:1559,2106`,
   `.pre-commit-config.yaml:43`, `justfile:10,240,255`. Guard a actualizar en el mismo cambio:
   `scripts/tests/test_canonical_gate_alignment.sh:51`. Ficha: `1.91.md`.
4. **Resolver MSRV-aware (1.84) — con un prerrequisito real**: hoy `.cargo/config.toml` no tiene
   `[resolver]` (`.cargo/config.toml:3-16`), `Cargo.toml:2` resuelve con `"2"` y **2 de los 6
   miembros no declaran `rust-version`** (`crates/webfang_benchmark/Cargo.toml`,
   `crates/webfang_test_utils/Cargo.toml`). EVALUAR, S: cerrar el MSRV de los dos manifiestos primero,
   después `incompatible-rust-versions = "fallback"` y re-resolver. Ficha: `1.84.md`.
5. **Dependency cooldowns (1.100)** — EVALUAR, S, bajo (seguridad). `.cargo/config.toml` no declara
   `[registry]`; las keys se aceptan en 1.100 (verificado). Complementa —no duplica— la política ya
   fail-closed de `deny.toml:47-66` + `scripts/check_advisory_policy.sh`: cierra la ventana entre la
   publicación de una versión comprometida y la aparición del advisory. Ficha: `1.100.md`.

Menciones fuera del top 5, mismo tema: **`build.warnings` (1.97, EVALUAR)** como segunda capa para
los comandos que hoy no gatean (`.cargo/config.toml` no tiene `[build]`), **`rustdocflags` en
`[target.'cfg(..)']` (1.96, EVALUAR)** para dejar de repetir `RUSTDOCFLAGS=-D warnings` en tres
sitios, y **`--emit=metadata` (1.97, EVALUAR)** para el paso de docs, a medir antes de adoptar.

## Las cinco preguntas del encargo

1. **¿`Cargo.toml` declara `[lints]` y los lints del gate cambiaron de grupo o nombre?**
   Workspace: `[workspace.lints.rust]` (`Cargo.toml:188-190`) y `[workspace.lints.clippy]`
   (`:192-204`), heredados por los seis miembros con `[lints] workspace = true`. Verificado con
   `clippy-driver -W help` del toolchain 1.100.0: `clippy::cognitive-complexity` **existe** (grupo
   `restriction`, nivel `allow`) y `clippy::too-many-lines` también (`pedantic`, `allow`). **No
   hubo renombre ni retiro que rompa el gate**: los cinco lints que el repo nombra
   (`unwrap_used`, `expect_used`, `disallowed_types`, `disallowed_methods`, `incompatible_msrv`)
   existen en 1.100; `clippy::double-neg` ya no existe pero tampoco se nombra (el chequeo pasó a
   rustc como `double-negations`).
2. **¿Hay entradas muertas en `[workspace.dependencies]`?** Sí, **7** (ver top 5 #2), enumeradas con
   las seis manifiestos cruzados; las cinco de crates de terceros no aparecen en ningún `Cargo.toml`
   del repo.
3. **¿`resolver`/`rust-version` habilitan `incompatible-rust-versions`?** La key es independiente de
   `resolver` y se acepta con `resolver = "2"` (verificado en 1.100). El hueco no es la versión del
   resolver sino que `crates/webfang_benchmark` y `crates/webfang_test_utils` no declaran
   `rust-version`.
4. **¿Algún script camina `target/` y se rompe con el layout de 1.100?** Uno solo, y es el grave:
   `scripts/seed_publish.sh` (`:301`, `:308`, `:328-329`, `:348-351`, `:360`). El resto de las
   rutas a `target/` son al **artefacto final upliftado** y sobreviven (verificado):
   `scripts/check_compatibility.sh:337`, `scripts/sandbox_smoke_chrome.sh:26-30`,
   `crates/webfang_core/tests/common/cli_harness.rs:79-85`; y `scripts/sweep_orphan_targets.sh:131`
   clasifica por `CACHEDIR.TAG`/`.rustc_info.json`, que 1.100 sigue escribiendo en la raíz.
5. **¿Los tests usan snapshots/nextest de forma que `--nocapture`/`#[bench]` afecten?** No. El
   runner es nextest (`.config/nextest.toml:10-39`); 0 usos de `--nocapture`/`--logfile`/
   `--test-threads` en `scripts/`, `.github/` y `justfile`; 0 `#[bench]` en `crates/` y 9 targets
   de bench con `harness = false` + criterion (`crates/webfang_core/Cargo.toml:196,230-273`). Los
   124 snapshots no capturan salida de libtest ni backtraces.

## Riesgos y vigilancia

- **Lints renombrados/eliminados + `-D warnings` = gate roto.** Descartado para la ventana: ningún
  nombre viejo sobrevive en config ni en atributos. Queda como vigilancia para versiones futuras: el
  repo depende de que `-W clippy::…` nombre lints existentes, y las únicas copias del nombre viven en
  archivos de config (`Cargo.toml`, `clippy.toml`) más los 9 sitios de línea de comandos. Mover los
  dos lints del ratchet a `[workspace.lints.clippy]` (top 5 #3) reduce esa superficie de 9 a 1.
- **`unexpected_cfgs` en `deny`** (`Cargo.toml:189`): un `cargo:rustc-cfg=…` nuevo en
  `crates/webfang_core/build.rs` sin su entrada en `check-cfg` rompe el build entero. Regla operativa
  vigente, no un cambio.
- **Dependencia del layout de `target/`**: además de `seed_publish.sh`, el fallback de
  `webfang_path()` asume `<target>/debug/webfang` (`crates/webfang_test_utils/src/bin_path.rs:106-107`,
  `crates/webfang_core/tests/common/cli_harness.rs:79-85`). Hoy es correcto (uplift preservado, y
  `CARGO_BIN_EXE` gana cuando existe), pero es la misma clase de suposición que rompió el publisher.
- **`default-features = false` redundante** en `crates/webfang_test_utils/Cargo.toml:17`: en edition
  2021 es un no-op silencioso que sólo funciona porque `Cargo.toml:26` dice lo mismo. Se vuelve
  relevante si alguien flipea la entrada del workspace sin mirar el miembro.
- **docs/`RUSTDOCFLAGS`**: el flag se fija por comando en tres sitios y el guard canónico afirma el
  literal; un `cargo doc` corrido a mano hoy no gatea nada (top 5, mención de 1.96).

## Huecos declarados (heredados de la investigación)

- **Clippy 0.1.90**: no hay fichas de lints para esa versión; no se inventó ninguna.
- **rustfmt**: las dos fichas de la ventana (1.86, 1.98) no tienen código afectado; las opciones
  `style_edition`/`version` no viajan en RELEASES.md y no se afirma nada sobre ellas.
- Los grupos de varios lints de Clippy que la investigación marcó `confianza: media` no cambian
  ningún veredicto: el veredicto `IGNORAR` se apoya en el **nivel efectivo** (verificado con
  `clippy-driver -W help`), no en el grupo.
- `resolver.incompatible-rust-versions` con `resolver = "2"`: la key se acepta (verificado), el efecto
  sobre el grafo no se midió acá → `confianza: media`, declarado en `1.84.md`.

## Método

- **Código Rust**: CodeDB con la raíz absoluta de este worktree (`codedb "$WT" search|symbol|read`).
  Ninguna cita de `.rs` sale de otra fuente.
- **Configuración, CI y scripts** (`Cargo.toml`, `clippy.toml`, `deny.toml`, `rust-toolchain.toml`,
  `.cargo/config.toml`, `.config/nextest.toml`, `.github/`, `scripts/`, `justfile`,
  `release-plz.toml`): `rg`/`grep` acotado, permitido por `AGENTS.md`.
- **Lista de lints y niveles**: `clippy-driver -W help` del toolchain instalado 1.100.0.
- **Semántica de las claves de cargo**: verificación empírica con proyectos mínimos en un directorio
  temporal fuera del worktree (con `CARGO_TARGET_DIR` propio, nunca el del repo):
  `[lints.cargo] unused_workspace_dependencies|unused_workspace_package_fields|missing_lints_inheritance`,
  `build.warnings = "deny"`, `registry.global-min-publish-age`, `resolver.incompatible-publish-age`,
  `resolver.incompatible-rust-versions`, y el layout real de `target/` con `CARGO_INCREMENTAL` en 0 y
  en 1.
- **Snapshots**: barrido de los 124 `.snap` de `crates/` (categorías Unicode y búsqueda de salida de
  libtest/backtraces).
