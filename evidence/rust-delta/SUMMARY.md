# SUMMARY — Rust Delta (1.81 → 1.100) para webfang

Síntesis de las 3 fases. Orden: **impacto × esfuerzo**. Base del worktree: `main@23abe0f9`.
Contexto: `edition = "2021"`, `rust-version = "1.100"`, `rustc 1.100.0`. **Toda la ventana es
adoptable sin subir MSRV**: no existe una sola recomendación que exija 1.101+, y todo lo `-Z`
quedó descartado explícitamente. La única decisión de plataforma es **Edition 2024**.

## Veredicto global en tres frases

1. webfang **ya vive en el subconjunto correcto** del lenguaje: `unsafe_code = "deny"` con 7
   bloques `unsafe` en producción y **ninguno desreferencia un puntero**, 0 `#[no_mangle]`, 0
   `static mut`, 0 `transmute`, 0 waker artesanal, 0 `thread_local!`.
2. El valor de la ventana **no está en features nuevas de lenguaje**, está en (a) dos defectos
   reales que nadie había visto, (b) la std cubriendo código escrito a mano, y (c) config de
   build/CI donde el manifiesto y el workflow se contradicen.
3. El delta de lenguaje es chico y la mayoría de los hallazgos son **negativos de primera clase**:
   "esto no aplica, y acá está la medición que lo prueba".

## Recuento de la revisión

| tema | fichas | ADOPTAR | EVALUAR | IGNORAR |
|---|---|---|---|---|
| `edicion-2024-deprecaciones` | 77 | veredicto global ADOPTAR | — | 13/15 cambios son no-op |
| `stdlib-io-red-fs-tiempo` | 44 | 8 | 1 | 40 |
| `errores-lints-unsafe` | 128 | 2 | 3 | 125 |
| `tooling-cargo-clippy-tests` | 105 | 3 | 8 | 94 |
| `lenguaje-tipos-traits` | 136 (19 aplicables) | 1 | 2 | 16 |
| `stdlib-iteradores-strings-colecciones` | 89 | 4 | 4 | 81 |
| `rendimiento-compilador` | 61 (+2 propios) | 2 | 5 | 56 |
| `async-concurrencia` | 32 | 1 | 0† | 31 |
| **total** | **672** | **21** | **23** (+1†) | **443** |

† `async-concurrencia` registra un `EVALUAR (política)` fuera del recuento por ficha: los 4
`if let Ok(..) = write()` que descartan trabajo al envenenarse. Lo absorbe el dueño de
`errores-lints-unsafe`, no el tema async.

## Top 10 por impacto × esfuerzo

### 1. `ErrorKind::NetworkDown` falta en las listas de reintento ⇒ una caída de red se reporta como bug
- veredicto: **ADOPTAR** · encontrado **dos veces por caminos independientes** (`stdlib-io` y `errores-lints`)
- evidencia: `crates/webfang_core/src/error/classification.rs:147-158` y `error/conversions.rs:16-47`; las listas gemelas de `domain/downloader_port.rs:310-318` están desincronizadas entre sí y con la std
- beneficio: `Io(...)` de red pasa de `InternalFatal` (**exit 3**) a `TransientRetriable` (**exit 69**): un crawler deja de morir donde debía reintentar
- esfuerzo: **S** · riesgo: **bajo** · MSRV: sí
- cambio: agregar `NetworkDown` (y verificar paridad de las tres listas) + un test unitario de `classify` sin red

### 2. `scripts/seed_publish.sh` está roto por el layout de artefactos de cargo 1.100
- veredicto: **ADOPTAR** · encontrado **dos veces** (`tooling` con probes de cargo 1.100, `rendimiento` contra un `target/` real)
- evidencia: `scripts/seed_publish.sh:294-329`, `scripts/seed_target.sh:88-103`; con cargo 1.100 el perfil expone `build/<pkg>/<hash>/{fingerprint,out}` y ya **no** hay `.fingerprint/` ni `deps/`
- beneficio: el publicador de seeds vuelve a funcionar; hoy los guards están verdes **porque los fixtures fabrican el layout viejo**
- esfuerzo: **M** · riesgo: **medio** (lane advisory en Windows no cubre esto) · MSRV: sí
- cambio: resolver artefactos por `cargo --message-format=json` en vez de caminar `target/`; dueño único: `tooling`

### 3. `from_utf8_lossy_owned` evita copiar la página renderizada (hasta 50 MiB)
- veredicto: **ADOPTAR** · evidencia: `infrastructure/downloader/obscura_downloader/mod.rs:443` (`from_utf8_lossy(&out_bytes).to_string()` materializa el `Cow` y `out_bytes` no se reusa, `:467-474`); segundo sitio `infrastructure/bridge.rs:136`
- beneficio: una allocación y copia de cuerpo entero **por página** en la ruta de render
- esfuerzo: **S** · riesgo: **bajo** · MSRV: sí (1.99)

### 4. Edition 2024 — **ADOPTAR**, pero medir primero en 2021
- veredicto: **ADOPTAR** · de 15 cambios del paquete, **2 tocan webfang hoy**, 13 son no-op verificados con CodeDB
- evidencia: `env::set_var`/`remove_var` → `unsafe` en 15 llamadas de `crates/webfang_test_utils/src/env_tests.rs`; resolver 3 implicado en workspace virtual (`Cargo.toml:2`, `:15`) + literal en `.github/workflows/ci.yml:224`
- paso 0 obligatorio: barrido `-W rust_2024_compatibility` **en edition 2021** (verificado con rustc 1.100: emite los mismos diagnósticos). No se corrió sobre el workspace porque `RUSTFLAGS` distinto invalida el cache compartido y arrastra BoringSSL
- esfuerzo: **S** de diff (1 archivo de tests + 2 líneas de manifiesto + 1 de CI) · **M** por la cola de auditoría de orden de drop · riesgo: **medio**
- riesgo residual: los 2 cambios de orden de drop no son enumerables estáticamente y el lint **no disparó** sobre el ejemplo canónico; con 144 `.lock()` en el árbol, eso lo cubre `nextest`, no el compilador

### 5. `fs2` se retira: `File::{lock, try_lock, unlock}` ya está en la std
- veredicto: **ADOPTAR** · evidencia: `infrastructure/export/vector_exporter.rs:6-15,147,430,459`, `infrastructure/export/record_store_file.rs:10,154,167`, `Cargo.toml:152`, `crates/webfang_core/Cargo.toml:130` (donde además hay un `allow(clippy::incompatible_msrv)` ya falso)
- esfuerzo: **M** · riesgo: **medio** (cambia el primitivo de lock en Windows, que ninguna lane Linux ejercita) · MSRV: sí (1.89)

### 6. `release.yml` overridea el perfil de release del manifiesto
- veredicto: **ADOPTAR** · evidencia: `.github/workflows/release.yml:50-51` duplica y **gana** sobre `Cargo.toml:232-233`: un cambio de perfil en el manifiesto nunca llega al release
- esfuerzo: **S** · riesgo: **bajo** · MSRV: n/a (no es una novedad de versión, es un defecto de config)

### 7. `total_cmp` en cuatro comparadores `f64` (uno duplicado)
- veredicto: **ADOPTAR** · evidencia: `infrastructure/crawler/sitemap_parser/xml_core.rs:178-185`, `infrastructure/crawler/batch_processor.rs:57-64` (**duplicado**), `application/vault_search.rs:196-200`, `infrastructure/scraper/dom_inspector.rs:212` — todos `partial_cmp(..).unwrap_or(Equal)`
- esfuerzo: **S** pero riesgo **medio**: con `NaN` no hay orden total y cambia dónde cae el elemento; revisar los tests de orden de sitemap/ranking antes de mergear

### 8. `fs::exists` distingue "no existe" de "no puedo verificar"
- veredicto: **ADOPTAR** · evidencia: `infrastructure/persistence/sqlite/connection.rs:68`, `cli/retention.rs:81` — hoy un *permiso denegado* se lee como *"no existe"*, y `retention` imprime éxito con 0 purgados
- esfuerzo: **S** · riesgo: **bajo** · MSRV: sí (1.81)

### 9. El guard SSRF reimplementa rangos IPv6 que la std ya expone
- veredicto: **ADOPTAR** · evidencia: `domain/ssrf_guard/classification.rs:378-380` y `:386-388` escriben las máscaras `0xfe00`/`0xffc0` a mano, bit-idénticas a `is_unicast_link_local`/`is_unique_local`
- esfuerzo: **S** · riesgo: **bajo** (guard de seguridad: el cambio es de expresividad, no de semántica) · MSRV: sí (1.84)
- no tocar: la std **no** cubre `fec0::/10` ni `100::/64`, y `raw_os_error()` en `output/file_saver/rename.rs:34` **debe** quedarse porque la std no decodifica 32/33 a `ResourceBusy`

### 10. `trim_prefix` ×5 y `floor_char_boundary` en el hot path MCP
- veredicto: **ADOPTAR** · evidencia: `strip_prefix(..).unwrap_or(original)` en `adapters/url_path.rs:74`, `application/resume.rs:41`, `cli/args/crawler.rs:142`, `cli/preflight/js_strategy.rs:340`, `infrastructure/obsidian/uri.rs:276`; y el bucle `while !is_char_boundary(end) { end -= 1 }` en `crates/webfang_mcp/src/mcp_server/provenance.rs:180-182`, que corre por cada resultado MCP que excede el tope
- esfuerzo: **S** · riesgo: **bajo** · MSRV: sí (1.91 / 1.100)

## EVALUAR — requieren una decisión humana o una medición

| asunto | evidencia | por qué no es ADOPTAR |
|---|---|---|
| Resolver MSRV-aware (1.84) | `crates/webfang_benchmark/Cargo.toml` y `crates/webfang_test_utils/Cargo.toml` **sin** `rust-version.workspace = true` | el resolver no puede proteger a los 2 miembros que no declaran MSRV: primero el campo, después el flag |
| `[lints.cargo]` + `unused_workspace_dependencies` (1.100) | 83 entradas, **7 muertas**: `Cargo.toml:27, 28, 94, 113, 114, 115, 131` | poner el lint en `deny` exige decidir antes si `webfang_mcp`/`webfang_cli` son entradas legítimas |
| 4 `.write()` que descartan trabajo al envenenarse | `application/crawler/crawl_scheduler.rs:125`, `crawl_task/fetch.rs:61`, `engine.rs:462`, `engine/checkpoint.rs:240` | viola la política de poison de `AGENTS.md`; no es una novedad de release, necesita dueño |
| Reintento sin `Arc::clone` + `String` por intento | `infrastructure/crawler/sitemap_parser/fetch.rs:163-170` + `retry_policy.rs:58-63` | **se puede hacer hoy sin ninguna novedad**: `F: FnMut() -> Fut` ya acepta `\|\| async { … }` en 2021 (probado) |
| `NetworkCause` con variantes de red (contrato JSONL) | `domain/error/cause.rs:41-73, :80, :119-129, :347-363` | el valor viaja en JSONL y el tipo lo documenta como contrato público: decisión del dueño, no limpieza |
| PGO por muestreo `-Cprofile-sample-use` (1.100) | `evidence/rust-delta/review/rendimiento-compilador/_status.md` (E1) | única palanca de runtime sin tocar código, pero **sin medición no hay veredicto**; `benches/BASELINES.md` está en `_pending` |
| `if let` guards (1.95) | `xml_core.rs:138-144`, `persistence.rs:159-168`, `crash_points.rs:160-166`, `config.rs:291-302` | legal en 2021 (probado), pero cada sitio necesita confirmación de que el brazo de fallback es equivalente |
| `assert_matches!` (1.96) | 42 sitios `assert!(matches!(..))` | no está en el prelude: regla para tests nuevos, no migración de 30 archivos |

## Defectos colaterales encontrados fuera del guion

- **`--max-chars` mezcla chars y bytes** en el cleaner: `infrastructure/text_chunker.rs:159` vs `:166-174`.
- **Mensaje en español en código**: `infrastructure/persistence/sqlite/blob.rs:39`, contra el "English only" de `AGENTS.md`.
- **`panic.message` duplica la ubicación**: `crates/webfang_mcp/src/mcp_server/panic_hook.rs:28` (1.81 `payload_as_str`).

## Lo que hay que seguir diciendo en voz alta

- 443 IGNORAR no son pereza: en un repo que ya compila en 1.100 con `-D warnings`, los lints de la
  ventana **no pueden estar rotos** (todo `error`/`deny` es vinculante y el árbol compila; todo
  `warn` ya revienta el gate). Lo accionable sólo sale de semántica de biblioteca o de config.
- Las búsquedas de CodeDB son trigram de una línea: un patrón partido en dos líneas puede escapar.
  Los "0 coincidencias" están **acotados por esa limitación**, no refutados.
- Dos release notes tenían datos dudosos y no se resolvieron a su favor: `BTreeMap::append` (1.93) y
  `cargo fix --all-targets` (1.89). Y dos APIs listadas como estabilizadas **no compilan** en 1.100:
  `Atomic<T>::from_mut` (`E0658 generic_atomic`, #130539) y `Thread::into_raw` (`E0658 thread_raw`,
  #97523). Criterio: **"compila en la MSRV" gana sobre "lo dice RELEASES.md"**.
- Huecos declarados: Clippy 0.1.90 (ni RELEASES.md ni CHANGELOG lo cubren), rustfmt `style_edition`
  (el book no está instalado) y los 5 protocolos de medición E1–E4 (ninguno ejecutado: un build
  desde cero implica BoringSSL).

## Candidatos a issue (listos para abrir)

| # | título | alcance | archivos | riesgo | MSRV |
|---|---|---|---|---|---|
| 1 | `fix(domain): NetworkDown falta en la clasificación de reintento` | S | `error/classification.rs`, `error/conversions.rs`, `domain/downloader_port.rs` | bajo | sí |
| 2 | `fix(ci): seed_publish.sh asume el layout de artefactos pre-1.100` | M | `scripts/seed_publish.sh`, `scripts/seed_target.sh`, fixtures | medio | sí |
| 3 | `perf(exporter): dejar de copiar la página renderizada en obscura` | S | `obscura_downloader/mod.rs`, `bridge.rs` | bajo | sí |
| 4 | `fix(infra): release.yml overridea el perfil de release` | S | `.github/workflows/release.yml`, `Cargo.toml` | bajo | n/a |
| 5 | `fix(infra): total_cmp en los comparadores f64 de ordenamiento` | S | `xml_core.rs`, `batch_processor.rs`, `vault_search.rs`, `dom_inspector.rs` | medio | sí |
| 6 | `refactor(exporter): retirar fs2 con File::lock` | M | `vector_exporter.rs`, `record_store_file.rs`, 2 `Cargo.toml` | medio | sí |
| 7 | `fix(cli): fs::exists no puede confundir permiso denegado con ausente` | S | `persistence/sqlite/connection.rs`, `cli/retention.rs` | bajo | sí |
| 8 | `chore(ci): migrar a Edition 2024 tras el barrido rust_2024_compatibility` | S+M | `Cargo.toml`, `env_tests.rs`, `ci.yml` | medio | sí |

## Ruta de lectura

- Defectos y arreglos baratos: `review/stdlib-io-red-fs-tiempo/1.83.md`, `review/tooling-cargo-clippy-tests/1.100.md`,
  `review/rendimiento-compilador/1.86.md`, `review/stdlib-iteradores-strings-colecciones/1.99.md`.
- Migración de edición: `review/edicion-2024-deprecaciones/_veredicto-migracion.md`.
- Modelo de errores y `unsafe`: `review/errores-lints-unsafe/_status.md`.
- Mediciones pendientes: `review/rendimiento-compilador/_status.md` (E1–E4).

## Método, para poder repetirlo o discutirlo

- Fuente primaria única: copia cruda de `rust-lang/rust/RELEASES.md` descargada **una vez**
  (`_raw/RELEASES.md`) y recortada a 20 secciones (`_raw/versions/1.81.md` … `1.100.md`).
- 8 investigadores (uno por tema, sin tocar el código) → 8 reviewers (uno por tema, decidiendo sólo
  con CodeDB sobre `crates/`, nunca `rg` sobre `.rs`, como exige `AGENTS.md`).
- Verificación empírica en 5 de 8 temas: snippets compilados y **ejecutados** con `rustc 1.100.0
  --edition 2021`; en `edicion-2024` además 2021 vs 2024; en `tooling` proyectos cargo mínimos en
  `TMPDIR` propio, nunca contra el `CARGO_TARGET_DIR` del repo.
- Cero escrituras fuera de `evidence/rust-delta/`. El repo principal quedó con `git status` vacío.
