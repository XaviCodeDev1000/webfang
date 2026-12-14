# Estado — errores-lints-unsafe (Fase 2, review)

Tema: modelo de errores (`Error`/`thiserror`/`?`, panics, `ErrorKind`, exit codes) y
`unsafe`/soundness (lints de compilador, punteros, FFI, `#[repr]`).

Ventana revisada: **1.81 → 1.100, 20/20 versiones.** Insumo:
`../../research/errores-lints-unsafe/` (**128 fichas**, no 137: el enunciado de la tarea dice
137; el `_status.md` de Fase 1 y el recuento real de los 20 archivos dan 128. Diferencia
reportada, no corregida por mí — `research/` es de solo lectura en esta fase).

| | cantidad |
|---|---|
| fichas revisadas | **128** |
| bloques de veredicto | **130** (2 fichas se desdoblan: `ErrorKind` de 1.83 en red/fs, y `QuotaExceeded`/`CrossesDevices` de 1.85) |
| ADOPTAR | **2** |
| EVALUAR | **3** |
| IGNORAR | **125** |

## La regla que explica el 96 % de IGNORAR

`Cargo.toml` raíz declara `rust-version = "1.100"` y el toolchain local es `1.100.0`, y el árbol
completa `main` en `23abe0f9`. Consecuencia dura:

1. Todo cambio de nivel **error/deny** de la ventana **ya es vinculante y el árbol compila** ⇒ no
   puede quedar un sitio afectado. No es una búsqueda, es un hecho del compilador. Acá caen los
   tres focos del investigador: `dangerous_implicit_autorefs` (deny desde 1.89),
   `invalid_null_arguments` (deny en 1.100), `deref_nullptr` (deny desde 1.93),
   `invalid_runtime_symbol_definitions` (deny desde 1.98).
2. Todo lint **warn-by-default** también está absorbido: el gate corre
   `cargo clippy --all-targets --all-features -- -D warnings`, así que un warn de rustc ya es un
   fallo duro del gate.
3. Lo único accionable es (a) lints `allow`/opt-in, (b) **semántica de biblioteca** —variantes
   nuevas de `ErrorKind`, `Infallible = !`, `payload_as_str`— y (c) texto de diagnóstico que
   rompe snapshots. **Las 5 recomendaciones salen de (b).**

## Inventario de `unsafe` de producción (lo que faltaba aportar)

CodeDB `word unsafe` sobre `crates/` da **44 coincidencias del token**; **22 son de producción**,
concentradas en tres módulos: 13 en `windows_console.rs`, 7 en `crash_points.rs` y 2 en
`forced_exit.rs`. De esas 22, sólo **8 son bloques `unsafe { }` reales**
(`forced_exit.rs:69`; `crash_points.rs:230,242,267,346`; `windows_console.rs:271,277,360`) — y
`crash_points.rs:346` vive en `#[cfg(all(test, feature = "crash-injection"))] mod tests`, así que
**7 bloques son de producción**; el resto son 6 `#[allow(unsafe_code)]`, el
`unsafe extern "system" fn` de `windows_console.rs:320` y comentarios `SAFETY`. Los tres módulos
llevan `#[allow(unsafe_code)]` porque el workspace declara
`[workspace.lints.rust] unsafe_code = "deny"` (`Cargo.toml:190`):

| módulo | sitios | qué hace |
|---|---|---|
| `crates/webfang_core/src/cli/shutdown/forced_exit.rs` | `:56`, `:69` | `libc::signal(SIG_DFL)` + `libc::raise` para morir por la señal del operador |
| `crates/webfang_core/src/cli/crash_points.rs` | `:221`, `:230`, `:242`, `:267`, `:336`, `:346` | `libc::getpid`/`kill(SIGKILL)`/`pause` del arnés de crash-injection |
| `crates/webfang_core/src/infrastructure/platform/windows_console.rs` | `:262`, `:271`, `:277`, `:319`, `:345`, `:360` | `SetConsoleCP`/`SetConsoleOutputCP`/`SetConsoleCtrlHandler` (cfg(windows)) |
| (tests) `crates/webfang_test_utils/src/env.rs` | `:49`, `:69`, `:98`, `:273`, `:305`, `:328`, `:375`, `:389`, `:422`, `:428` | `set_var`/`remove_var` del harness (12 apariciones del token) |

Ningún `unsafe` de producción **desreferencia un puntero**: todos pasan enteros y constantes a
funciones de `libc`/`windows_sys`. De ahí los cuatro hallazgos negativos de primera clase:

- **`unsafe { (*p).m() }` no existe** ⇒ `dangerous_implicit_autorefs` (el patrón que el enunciado
  pedía buscar como "hallazgo de primera clase") rompe cero archivos.
- **`unsafe fn` con cuerpos inseguros sin `unsafe {}` interno: no existen.** El único `unsafe fn`
  del árbol es `windows_console.rs:320` (`ctrl_handler`, `extern "system"`), cuyo cuerpo sólo lee
  un `OnceLock` y hace un `send` no bloqueante; y `unsafe_op_in_unsafe_fn` no está habilitado en
  ningún crate (CodeDB → 0 fuera de `.agents/skills` y `evidence/`).
- **`#[no_mangle]`/`export_name`/`link_section`: 0.** `crates/webfang_core/build.rs:1-18` sólo
  emite `cargo:rustc-cfg=loom` y `cargo:rerun-if-changed` — ningún `rustc-link-arg` y ningún
  linker script. La colisión con libc/BoringSSL que 1.98/1.99 hacen `deny` **no tiene puerta de
  entrada**.
- **`as_ptr()`/`as_mut_ptr()` desde temporales: no existen.** Los 4 `as_ptr` del árbol se
  consumen en la misma expresión (`wreq_downloader.rs:336`, `semantic_cleaner/text.rs:82`,
  `compression_handler.rs:352,362`).

## Top 5

1. **ADOPTAR — `NetworkDown` falta en la lista de kinds transitorios.**
   `crates/webfang_core/src/error/classification.rs:147-158` (lista) y
   `crates/webfang_core/src/error/conversions.rs:16-47` (sniffer de texto). Una caída de interfaz
   (`ENETDOWN`) —lo que pasa en un scraper largo sobre VPN/Wi-Fi— hoy cae en `ErrorKind::Other` →
   `ScraperError::Io(_)` → `PermanentFatal` (`classification.rs:82`), y en el camino `Download` →
   `InternalFatal` (`classification.rs:26-30`): **una caída de red se reporta como bug de
   webfang, exit 3 en vez de 69, sin reintento.** Variante estable desde 1.83. Esfuerzo S,
   riesgo bajo.
2. **ADOPTAR — `PanicHookInfo::payload_as_str`.**
   `crates/webfang_mcp/src/mcp_server/panic_hook.rs:28`. Hoy `panic.message = %info` y el
   `Display` de `PanicHookInfo` **incluye la ubicación**, que el hook ya publica por separado en
   `panic.location` (`:29`): el evento JSONL sale con el mensaje duplicado y sucio. Estable desde
   1.81. Esfuerzo S, riesgo bajo.
3. **EVALUAR — ampliar el contrato `NetworkCause`.** `crates/webfang_core/src/domain/error/cause.rs:41-73`,
   `:80` (`ALL`), `:119-129` (`as_str`), `:347-363` (`classify`). `HostUnreachable`,
   `NetworkUnreachable` y `NetworkDown` son tres causas operativamente distintas que hoy colapsan
   en `NetworkCause::Unknown`. El enum es **contrato público que viaja en el trace JSONL** (lo dice
   el doc del tipo, `:36-40`, y el de `ALL`, `:78-80`): agregar valores es un acto de contrato con
   su fila en `docs/error-classification-matrix.md`, no una limpieza. Esfuerzo M, riesgo medio.
4. **EVALUAR — `ErrorKind::StorageFull` (1.83) / `QuotaExceeded` (1.85) para diagnóstico de sink.**
   `crates/webfang_core/src/error/classification.rs:71-82` y
   `crates/webfang_core/src/cli/error.rs:367-378`. La clase actual (`PermanentFatal` → exit 74) es
   correcta y **no debe cambiar**; lo que falta es distinguir "disco lleno / cuota superada" de un
   `EACCES` genérico en el evento estructurado (campo `io_kind`). Esfuerzo S, riesgo bajo.
5. **EVALUAR — `Infallible = !` (1.100): auditoría de 15 sitios de producción.**
   El más estructural es `crates/webfang_core/src/infrastructure/persistence/pool.rs:25`
   (`deadpool::managed_reexports!` con `std::convert::Infallible` como error de creación); luego
   `application/container.rs:347,391`, `infrastructure/bridge.rs:121`,
   `infrastructure/export/record_store.rs:68`, `domain/ssrf_guard.rs:462`,
   `cli/batch_flow.rs:361`, `cli/args/mod.rs:563,588`, `cli/scrape_resume.rs:150`,
   `mcp_server/server.rs:102`, `handlers/export.rs:211`, `network/session_pool_pick.rs:44`,
   `domain/site/crawler_config.rs:194`, `domain/proxy_config.rs:257`,
   `downloader/chromiumoxide_downloader.rs:128,246` (39 coincidencias totales). El fallback del
   never type cambia a `!` **en las tres ediciones**, y el workspace es `edition = "2021"`: puede
   re-tipar una expresión con `?` en silencio. No hay rotura hoy (el árbol compila en 1.100);
   es riesgo latente, no migración. Esfuerzo M, riesgo medio.

## Mapa del modelo de errores: razones para los IGNORAR del bloque (5)

El enunciado pedía contrastar la clasificación de errores frente a `ErrorKind`/`Box<dyn Error>`.
Mapa verificado (es el que sostiene los veredictos 1, 3 y 4):

| pieza | archivo | rol |
|---|---|---|
| funnels | `crates/webfang_core/src/error.rs:16` (`ScraperError`), `:44`/`:67` (`Network`/`Download` con `#[source] Box<dyn Error + Send + Sync>`) | `thiserror`; nunca `Box<dyn Error>` como error de dominio |
| clase operativa | `crates/webfang_core/src/error/classification.rs:14-125` (`ScraperError::classify`), `:143-185` (`is_transient_network`), `:202-243` (`is_dns_or_tls_transport_failure`) | `ErrorClass` desde `io::ErrorKind` + texto enumerado |
| síntesis de kind | `crates/webfang_core/src/error/conversions.rs:16-48` (`io_kind_for_network_message`) | olfatea el texto del transporte para fabricar un `ErrorKind` |
| causa pública | `crates/webfang_core/src/domain/error/cause.rs:41-150`, `:219-306`, `:336-388` | `NetworkCause` (contrato JSONL), `CauseCarrier`, `cause_in_chain` |
| error de CLI | `crates/webfang_core/src/cli/error.rs:51` (`CliError`), `:143` (`CliExit`), `:198-434` (mapeo clase→exit) | 12 exit codes curados (0/2/3/64/65/69/70/71/74/76/77/78) |

`raw_os_error()` aparece **una sola vez** en todo el árbol:
`crates/webfang_core/src/infrastructure/output/file_saver/rename.rs:34`, en un brazo
`#[cfg(windows)]` de reintento de `rename` (sharing/lock violation) que **no clasifica errores de
red**. La postura "clasificar por `ErrorKind`, nunca por `raw_os_error()`" se sostiene; 1.83/1.85/
1.97/1.100 la hacen más cierta en Windows y Unix, y por eso los veredictos son IGNORAR con nota
positiva (`1.97.md`) en lugar de recomendaciones.

## Nota de método

- Cero `rg`/`grep`/`Read`/`cat` sobre `.rs`: todo el código se consultó con
  `codedb <abs-root> word|search|read|outline`. `rg` sólo sobre `evidence/`, `Cargo.toml`,
  `.cargo/`, `.github/workflows/` y `*.snap`.
- Raíz usada en todas las consultas:
  `/home/xavi/Projects/Rust/webfang-worktrees/docs-rust-delta`.
- "CodeDB sin coincidencias" se usó como evidencia sólo después de comprobar que el índice tiene
  `root` = este worktree y `head` = `23abe0f9`.
- Todos los `archivo:línea` citados salen de una salida real de CodeDB. Sin líneas inventadas.
