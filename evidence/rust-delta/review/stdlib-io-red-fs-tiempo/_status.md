# Estado — revisión del tema `stdlib-io-red-fs-tiempo`

Fase 2 (review) cerrada: **20/20 versiones revisadas** (1.81 → 1.100), **49 veredictos** sobre las
44 fichas de `research/stdlib-io-red-fs-tiempo/` (la ficha de las 16 `ErrorKind` de 1.83 se parte en
cuatro recomendaciones y las de `add_extension`/`is_empty` incluyen una novedad cada una).

Método: CodeDB con la raíz absoluta de este worktree (`codedb "$WT" word|search|callers|symbol|
read|outline`). Ninguna cita de `archivo:línea` sale de otra fuente. `rg` sólo se usó sobre
`Cargo.toml`. Firmas y tablas de decodificación de la std contrastadas con la documentación y con
DeepWiki (`rust-lang/rust`): `decode_error_kind` de Unix (errno → kind) y de Windows (código → kind).

## Recuento

| veredicto | total |
|---|---|
| ADOPTAR | 8 |
| EVALUAR | 1 |
| IGNORAR | 40 |

| versión | A | E | I | notas |
|---|---|---|---|---|
| 1.81 | 1 | 0 | 3 | `fs::exists` es el único adoptable; CVE de batch files ya heredado |
| 1.82 | 0 | 0 | 2 | `make_mut`, illumos/Solaris: sin código afectado |
| 1.83 | 1 | 1 | 5 | el núcleo del tema: kinds de red en la etapa 4; `ResourceBusy` es una trampa |
| 1.84 | 1 | 0 | 1 | `is_unique_local`/`is_unicast_link_local` reescritos en el guard SSRF |
| 1.85 | 0 | 0 | 2 | `CrossesDevices` imposible por construcción (temp y final en el mismo directorio) |
| 1.86 | 0 | 0 | 2 | corrección heredada del toolchain; sin workaround que retirar |
| 1.87 | 0 | 0 | 4 | `Path::display()` ya cubre los campos de `tracing`; no hay pipes propios |
| 1.88 | 0 | 0 | 0 | sin novedades del tema |
| 1.89 | 1 | 0 | 3 | `File::lock` retira la crate `fs2` de la cadena de persistencia |
| 1.90 | 0 | 0 | 2 | `dirs` cubre home; sin sockets Unix |
| 1.91 | 2 | 0 | 4 | `from_mins`/`from_hours` y `add_extension` (este último con un borde no-UTF-8) |
| 1.92 | 0 | 0 | 0 | sin novedades del tema |
| 1.93 | 0 | 0 | 1 | no hay nanosegundos en `u128` |
| 1.94 | 0 | 0 | 1 | API de nombre no confirmado y sin código afectado |
| 1.95 | 0 | 0 | 0 | sin novedades del tema |
| 1.96 | 0 | 0 | 0 | sin novedades del tema |
| 1.97 | 0 | 0 | 2 | webfang no escribe en sockets propios; UEFI fuera de target |
| 1.98 | 1 | 0 | 4 | `Path::is_empty` en 4 sitios; `env::Vars` sin impacto (ya se recoge) |
| 1.99 | 0 | 0 | 2 | `File::set_times` ya se usa; no hay frescura por `Last-Modified` |
| 1.100 | 1 | 0 | 2 | `trim_prefix` reemplaza un `strip_prefix(...).unwrap_or(path)` |

## Top 5 por valor

1. **1.83 — `ErrorKind` de red en la clasificación de reintento** (`ADOPTAR`, M, riesgo medio).
   `domain/downloader_port.rs:310-318` (`is_transient_io`) no incluye
   `HostUnreachable`/`NetworkUnreachable`/`NetworkDown`, mientras
   `error/classification.rs:143-158` sí incluye dos de las tres y ninguna incluye `NetworkDown`: un
   fallo de red que llega como `DownloadError::Io` se clasifica `InternalFatal` → exit 3 («defecto de
   webfang») en vez de `TransientRetriable` → exit 69. Es la intención declarada de #537 y del
   contrato de la matriz (`domain/error/crawl_error/classify.rs:87`).
2. **1.89 — `File::{lock, unlock}` en lugar de `fs2`** (`ADOPTAR`, S, riesgo medio).
   `infrastructure/export/vector_exporter.rs:6-15,147,430,459` y
   `infrastructure/export/record_store_file.rs:10,154,167`; la dependencia está en `Cargo.toml:152` y
   `crates/webfang_core/Cargo.toml:130`. Retira una crate del store y un
   `#![allow(clippy::incompatible_msrv)]` cuyo motivo ya es falso a MSRV 1.100.
3. **1.84 — `Ipv6Addr::is_unique_local` / `is_unicast_link_local`** (`ADOPTAR`, S, riesgo bajo).
   `domain/ssrf_guard/classification.rs:378-380` y `:386-388` reescriben a mano `fc00::/7` y
   `fe80::/10` con las mismas máscaras que la std: el guard SSRF deja de mantener su propia
   aritmética de rangos privados.
4. **1.81 — `fs::exists`** (`ADOPTAR`, M, riesgo bajo).
   `infrastructure/persistence/sqlite/connection.rs:68` y `cli/retention.rs:81` confunden «no puedo
   mirar» con «no existe» (`retention` imprime éxito y 0 archivos purgados tras un fallo de
   permisos).
5. **1.100 — `Path::trim_prefix`** (`ADOPTAR`, S, riesgo bajo).
   `infrastructure/obsidian/vault_reader.rs:162-166` es el idioma exacto que la std nombra:
   `strip_prefix(...).unwrap_or(path)` → `trim_prefix(...)`.

Menciones: `PathBuf::add_extension` (1.91, `application/resume.rs:95-100`, con el borde de extensión
no-UTF-8) y `Path::is_empty` (1.98, cuatro sitios) quedan fuera del top 5 sólo por tamaño.

## Lo que NO hay que tocar

- `infrastructure/output/file_saver/rename.rs:34` compara `raw_os_error()` contra
  `ERROR_SHARING_VIOLATION (32)` / `ERROR_LOCK_VIOLATION (33)`. **No** se puede «modernizar» a
  `ErrorKind::ResourceBusy`: la tabla `decode_error_kind` de Windows no incluye 32 ni 33 (decaen a
  `Uncategorized`); `ResourceBusy` sólo decodifica `ERROR_BUSY` (170). Es el único `raw_os_error()`
  de `crates/` y está ahí por necesidad.
- `domain/ssrf_guard/classification.rs:358-360` (`fec0::/10`) y `:370-373` (`100::/64`) no tienen
  equivalente en la std y siguen siendo código propio legítimo.

## Pendiente de decisión (EVALUAR)

- 1.83, `NetworkCause` (`domain/error/cause.rs:336-364`): las kinds de red nuevas caen hoy en
  `Unknown`. Añadir un valor al enum es cambiar un contrato público del JSONL de traza; el exit code
  correcto ya lo arregla el punto 1 del top 5, así que la decisión es de producto/observabilidad, no
  de corrección.
