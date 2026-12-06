# Veredicto de migración — `edition = "2021"` → `"2024"`

Tema: `edicion-2024-deprecaciones`. Fase 2 (review) de la misión "Rust Delta".
Raíz auditada: `/home/xavi/Projects/Rust/webfang-worktrees/docs-rust-delta` (`docs/rust-delta`, base `23abe0f9`).
Insumo: `research/edicion-2024-deprecaciones/` (20 archivos de versión, 83 fichas) + `_ed2024-guia-migracion.md`.
`MANIFEST.md` y `SUMMARY.md` no se tocaron; el código es de solo lectura.

## Veredicto global: **ADOPTAR** — con un paso previo obligatorio

La migración es **acotada y hoy casi gratuita**: de los 15 cambios del paquete, **2 tocan código
existente** (uno solo, en realidad: `env::set_var`/`remove_var` en 15 líneas de un archivo de tests)
y el resto son *no-ops* verificados con CodeDB, no supuestos. El árbol ya está preparado: la
toolchain es `1.100.0` (`rust-toolchain.toml`), los 6 miembros heredan la edición
(`edition.workspace = true`, 0 overrides) y la dependencia vendorizada `vendor/arapuca` **ya compila
con `edition = "2024"`** — el workspace hoy es la única pieza en 2021.

Lo que decide el veredicto no es el volumen de código sino **la asimetría de la información**: la
edición 2024 no se puede medir después del flip sin pagar el flip entero. Se puede medir **antes**,
en 2021, con los mismos lints:

```bash
cargo check --all-targets --all-features   # con RUSTFLAGS="-W rust_2024_compatibility -W tail-expr-drop-order"
```

Verificado con `rustc 1.100.0`: compilando en `--edition 2021`, `-W rust_2024_compatibility` emite
los diagnósticos de la edición 2024 tal cual (`warning[E0133]` de `unsafe_op_in_unsafe_fn`,
`cannot explicitly borrow within an implicitly-borrowing pattern ... this changes meaning in Rust
2024`, `this method call resolves to <&Box<[T]> as IntoIterator>::into_iter ... will resolve to
<Box<[T]> as IntoIterator>::into_iter in Rust 2024`). `rustc -W help` confirma que el grupo
`rust-2024-compatibility` contiene exactamente los 14 lints que enumera la guía. **Ese barrido
convierte el flip en una decisión informada en vez de una apuesta** — es el paso 0 de este veredicto,
y se puede adoptar hoy sin cambiar la edición.

Riesgo `medio` (no `bajo`) por dos razones que ningún lint enumera: los dos cambios de **orden de
drop** son observables solo en ejecución, y el gate de webfang corre con `-D warnings`
(`[workspace.lints]`), así que cualquier warning nuevo es build roto, no cosmética.

## Inventario de impacto por cambio

Estado medido con CodeDB sobre `crates/` en `23abe0f9`. "¿Afecta hoy?" = ¿hay código que hoy compila
en 2021 y deja de compilar, o cambia de significado, al fijar `edition = "2024"`?

| # | Cambio (lint) | ¿Afecta hoy? | Evidencia | Fix |
|---|---|---|---|---|
| 1 | `unsafe_op_in_unsafe_fn` | **No** (1 sitio, 0 ediciones) | `crates/webfang_core/src/infrastructure/platform/windows_console.rs:320` — `unsafe extern "system" fn ctrl_handler`, el **único** `unsafe fn` del workspace (`search --regex 'unsafe (extern "[^"]*" )?fn '` → 1 resultado, todo lo demás en `.agents/`, `evidence/`). Su cuerpo (`console_event_name`, `EVENTS.get()`, `sender.send`) **no** ejecuta ninguna operación insegura | ninguno. Pero es `cfg(windows)`: se cierra con `scripts/check_windows_platform.sh`, no con un `cargo check` en Linux |
| 2 | `missing_unsafe_on_extern` | **No** | `search --regex 'extern "[A-Za-z_+-]+" \{'` → **0** bloques `extern` en `crates/`. Las funciones Win32 llegan ya declaradas por el crate `windows_sys` (`windows_console.rs:265-266`, `:347`) | ninguno |
| 3 | `unsafe_attr_outside_unsafe` (`#[unsafe(no_mangle)]`…) | **No** | `search --regex '#\[unsafe\('` → **0**; `#\[(no_mangle|export_name|link_section)` → **0** en `crates/` (65 resultados, todos en `.agents/`/`evidence/`) | ninguno |
| 4 | `gen` como palabra reservada | **No** | `search --regex '\bgen\b'` en `crates/` → 1 resultado, y es un **comentario** en `crates/webfang_cli/Cargo.toml:26` (`scripts/gen-cli-reference.sh`) | ninguno |
| 5 | Captura de lifetimes en RPIT (`impl_trait_overcaptures`) | **No** (0 roturas; 1 firma se vuelve más estricta) | 10 `-> impl Trait` en `crates/`. De producción: `crates/webfang_core/src/di.rs:25` (toma `Config` por valor, sin lifetimes), `crates/webfang_core/src/adapters/downloader/naming.rs:14` (`Response` por valor), `crates/webfang_core/src/domain/url_validator.rs:34` (`&self`, `&Url` → en 2024 el opaco los captura), `crates/webfang_mcp/src/mcp_server/validation/path.rs:98` (el único lifetime en scope ya está en sus bounds). El único call site del opaco más estricto, `crates/webfang_core/tests/ssrf_layer2_coverage_test.rs:185`, hace `.await` en la misma expresión con los préstamos vivos | ninguno. Si un call site futuro necesita soltar el préstamo antes de esperar el future, la herramienta es `+ use<>` (estable desde 1.82) |
| 6 | `static_mut_refs` | **No** | `search --regex '^\s*(pub )?static mut '` → **0** en `crates/` (6 resultados, todos fuera). El estado global ya es `OnceLock`/`LazyLock` (`windows_console.rs:301`, `:306`; `crates/webfang_core/src/domain/html_extraction/dom_pruner.rs:20`) | ninguno |
| 7 | Binding modes `ref` / `ref mut` redundantes | **No** | ~40 patrones `Some(ref x) = self.<campo>` (p. ej. `crates/webfang_core/src/application/progress_observer.rs:42`, `:61`, `:81`, `:101`, `:122`, `:142`) matchean un *place* de tipo `Option<T>`, no una referencia: binding mode `move`, `ref` explícito y legal en 2024. El caso que rompe es el scrutinee de tipo referencia: `search --regex '\(ref (mut )?[a-z_]+\) = &'` → **0** resultados, y `= \*` → **0** | ninguno |
| 8 | `env::set_var` / `remove_var` pasan a `unsafe` | **SÍ — el único cambio con código que hoy falla** | `crates/webfang_test_utils/src/env_tests.rs:10, 26, 37, 46, 57, 67, 68, 92, 107, 118, 138, 139, 172, 176, 212` — 15 llamadas crudas, ninguna dentro de `unsafe {}`. La cabecera del archivo es sólo `use std::env;` (`env_tests.rs:3`) | ver §"El único cambio que duele" |
| 9 | Prelude 2024 (`Future`/`IntoFuture`) | **No** (sí gana ergonomía) | `search --regex '(struct\|trait\|type\|enum) Future'` → 2 resultados, **ambos fuera** de `crates/`: no hay tipo propio ni glob-import que colisione. ~50 módulos escriben `use std::future::Future;` explícito; siguen siendo válidos después del flip (los imports redundantes con el prelude no disparan `unused_imports`) | ninguno obligatorio; borrar los imports es limpieza posterior, nunca parte del flip |
| 10 | `Box<[T]>::into_iter` cambia de item | **No** | un solo `Box<[T]>` en el árbol: `crates/webfang_mcp/src/bin/mcp_server_stdio.rs:262` (`chunk: Box<[u8]>`), y **nunca** se llama `.into_iter()` sobre él (se indexa: `&mut this.chunk[..stage_len]`) | ninguno |
| 11 | Temporales del scrutinee en `if let` (`if_let_rescope`) | **No** (0 dependencias observables) | 0 `if let` cuyo scrutinee produzca un guard: `search --regex 'if let (Some\|Ok)\([^)]*\) = [a-zA-Z_.:]+\(...\)\.(lock\|read\|write\|borrow\|try_lock)'` → **0** en `crates/`, y `if let Ok(x) = ...lock()` → **0** en todo el repo. El caso clásico de deadlock que este cambio arregla **no existe acá** | ninguno. Es una corrección, no una rotura: no "arreglar" código para recuperar el orden viejo |
| 12 | Orden de drop de la tail expression (`tail_expr_drop_order`) | **No determinable estáticamente** | el lint está en el grupo (`rustc -W help` → `tail-expr-drop-order allow "Detect and warn on significant change in drop order in tail expression location"`) pero **no disparó** sobre el ejemplo canónico de la guía (struct con `impl Drop` manual) compilado con `-W` en 2021/1.100, ni antes ni después del flip. No es red de seguridad | auditoría dirigida, no enumeración: los candidatos son los sitios con guard en posición final (`MutexGuard`/`RwLockReadGuard`/handles). `nextest` es la única red real |
| 13 | Guarded strings (`rust_2024_guarded_string_incompatible_syntax`) | **No** | todas las apariciones de `#"` son raw strings `r#"…"#` bien formados (`crates/webfang_core/src/infrastructure/converter/html_to_markdown.rs:416`, `crates/webfang_core/src/infrastructure/output/frontmatter.rs:332`). Cero sintaxis de guarda | ninguno |
| 14 | `let`-chains (habilitadas **solo** en 2024) | **No** (hoy imposible) | `search --regex '&& let '` → **0** en `crates/`; en 2021 no compila (`error: let chains are only allowed in Rust 2024 or later`) | ninguna acción de migración; es una ganancia que se habilita |
| 15 | Resolver de Cargo / edición por crate | **SÍ — decisión obligatoria** | la raíz es un workspace **virtual** (`Cargo.toml` abre con `[workspace]`, sin `[package]`) y declara `resolver = "2"` explícito. `edition` vive en `[workspace.package]` y los 6 miembros heredan (`edition.workspace = true`). Fuera del workspace y con edición propia: `fuzz/Cargo.toml:5` y `tools/intra-crate-lint/Cargo.toml:4` (`2021`) — correcto que la conserven. Dependencia vendorizada `vendor/arapuca/Cargo.toml:4` ya es 2024 | subir `resolver` a `"3"` en el mismo commit que la edición; **no** tocar la edición de `fuzz/` ni de `tools/intra-crate-lint/` |

**Resumen: 2 de los 15 cambios afectan a webfang hoy** — el #8 con 15 líneas reales de código a
cambiar, y el #15 con una decisión de manifiesto. Los otros 13 son *no-ops* verificados.

### Efectos colaterales del mundo real (fuera de `crates/`, siguen siendo parte del flip)

| Sitio | Qué pasa | Acción |
|---|---|---|
| `.github/workflows/ci.yml:224` — `rustc --edition 2021 -O crates/webfang_benchmark/src/bin/ci_plan.rs` | compila un binario **standalone** con la edición hardcodeada, fuera de cargo y fuera de la herencia del workspace | actualizar el literal en el mismo commit, o el `ci_plan` sigue compilando con reglas 2021 mientras su crate ya está en 2024 (exactamente el "miembro olvidado" que la guía marca como riesgo clásico) |
| `scripts/check_windows_platform.sh:61` | extrae la edición de `[workspace.package]` con `awk` y la replica en el crate espejo | **se actualiza solo**; es la razón por la que los brazos `cfg(windows)` del #1 no quedan ciegos |
| `crates/webfang_test_utils/Cargo.toml:17` — `webfang_core = { workspace = true, default-features = false }` | desde 1.99 el override de `default-features` sobre una dependencia heredada **sólo aplica en edición 2024** (RFC 3945). Hoy el workspace ya declara `default-features = false` (`Cargo.toml:26`), así que el resultado neto es el mismo | verificar con `cargo tree -e features` antes/después; borrar el literal redundante para que no sugiera un control que no ejerce |
| `scripts/test_*.sh` (4 sitios con `edition = "2021"` en manifiestos sintéticos) | fixtures de tests de scripts, no el árbol real | sin acción; si alguno parsea la edición del workspace, revisarlo en el mismo PR |

## El único cambio que duele: `env::set_var` / `remove_var` (15 sitios)

**La parte buena:** el wrapper de producción **ya está pagado**. `crates/webfang_test_utils/src/env.rs`
envuelve cada mutación en `unsafe { … }` bajo `ENV_LOCK` con comentario `// SAFETY:` y
`#[allow(unsafe_code)]` (`env.rs:49`, `:56`, `:69`, `:76`, `:98`, `:273`, `:305`, `:328`, `:375`,
`:389`, `:422`, `:428`). Verificado empíricamente con `rustc 1.100.0` que eso **no** genera
`unused_unsafe` hoy:

```text
$ rustc --edition 2021 -D warnings probe.rs      # deny(unsafe_code) + #[allow(unsafe_code)] + unsafe { env::set_var(..) }
exit=0
$ rustc --edition 2024 -D warnings probe.rs
error[E0133]: call to unsafe function `set_var` is unsafe and requires unsafe block
  --> probe.rs:4:17   (la misma llamada, sin el bloque unsafe)
exit=1
```

Es decir: **el `unsafe` del wrapper no hay que re-litigar; las 15 llamadas crudas sí.**

**Por qué el fix "correcto" (inyectar por parámetro) no aplica acá.** Las 15 llamadas viven en tests
que ya sostienen el lock antes de mutar: `let _lock = env_lock(); env::set_var(..)` (patrón de
`env_tests.rs:9-10`, `:25-26`, `:36-37`, …). `env_lock()` es un `MutexGuard<'static, ()>` de
`std::sync::Mutex` (`env.rs:28`), **no reentrante**, y `env_set`/`env_remove` toman ese mismo lock
por dentro (`env.rs:51-53`, `:71-73`). Reescribir esos tests con `env_set` produce **deadlock**, no
migración. La guía acierta en la dirección (no envolver en `unsafe` por reflejo) y el código muestra
que en estos 15 sitios el `unsafe` mecánico **sí** es la respuesta — con la justificación real ya
escrita en `env.rs`.

**Cambio propuesto:** añadir al lado de `env_set`/`env_remove` un par `env_set_locked` /
`env_remove_locked` (mismo `unsafe { }` + `// SAFETY:` + `#[allow(unsafe_code)]`, `# Panics` o
`# Safety` documentando "el llamador ya sostiene `ENV_LOCK`"), y reescribir las 15 líneas de
`env_tests.rs` para usarlo. Ventajas: las 15 líneas dejan de repetir `unsafe`, el `unsafe_code =
"deny"` del workspace sigue teniendo exactamente un lugar donde se permite (el módulo `env`), y el
`env_invariant_scan` (`crates/webfang_test_utils/tests/env_invariant_scan.rs`) no cambia de
contrato. Alternativa mínima, si se prefiere no tocar la API pública: `unsafe { }` + `#![allow(unsafe_code)]`
en la cabecera de `env_tests.rs` (una sola directiva para 15 sitios).

## Las 5 deprecaciones que más duelen (ordenadas por coste real)

| # | Deprecación | Por qué duele | Coste |
|---|---|---|---|
| 1 | **`env::set_var`/`remove_var` → `unsafe`** (1.85) | el único cambio con código que hoy **no compila** en 2024; cae en el harness de tests, que es la red de seguridad de todo lo demás, y ahí el fix idiomático (inyectar por parámetro) no aplica porque el lock ya está tomado | 15 líneas en 1 archivo + 2 helpers |
| 2 | **Resolver 3 implicado en un workspace virtual** (1.85/1.99) | no es un warning si `resolver` está explícito (aquí lo está, `"2"`), así que **falla en silencio**: la semántica de resolución queda en 2 y la edición dice 2024. Requiere decisión explícita, no aplica solo | 1 línea, decisión de release |
| 3 | **`default-features` heredado deja de ignorarse** (1.99, RFC 3945) | cambia el grafo de features **por edición**: lo que hoy es un literal inerte (`webfang_test_utils/Cargo.toml:17`) pasa a mandar. Aquí el resultado neto es cero porque el workspace ya lo declara, pero el mecanismo es de los que rompen builds ajenas al diff | verificación con `cargo tree`, 0 líneas |
| 4 | **Orden de drop (`if let` y tail expression)** (1.85) | invisible al compilador y al `cargo fix`; con 144 `.lock()` en el workspace, es el lugar donde una migración "verde" puede cambiar el comportamiento de concurrencia en producción | 0 líneas, N horas de auditoría |
| 5 | **`gen` / `unsafe extern` / atributos `unsafe(...)` / `static mut`** (1.85) | los cuatro hits famosos del blogging sobre 2024. En webfang: **0, 0, 0, 0**. Duele sólo si alguien presupuesta la migración leyendo la lista de lints en vez de midiendo el árbol | 0 |

Fuera del top-5 por falta de impacto, pero con nota: `#[expect]` (1.81) está usado **1** vez
(`crates/webfang_core/src/cli/batch_flow.rs:297`) frente a **160** `#[allow(...)]`. No es una
deprecación, es la herramienta que la guía recomienda para esta migración y que el repo casi no usa.

## Esfuerzo y riesgos

| Dimensión | Valor |
|---|---|
| **Esfuerzo** | **S** acotado → **M** en el PR completo: 1 archivo de tests (15 líneas + 2 helpers), `Cargo.toml` raíz (2 líneas: `edition`, `resolver`), `.github/workflows/ci.yml` (1 literal), `crates/webfang_test_utils/Cargo.toml` (borrar 1 literal redundante). Los 13 cambios restantes son *no-ops* |
| **Riesgo** | **medio**. `bajo` por el diff (todo local, tests existentes); `alto` por la cola de comportamiento (orden de drop) y por `-D warnings`: cualquier warning nuevo es build roto. Mitigación: el barrido `-W rust_2024_compatibility` en 2021 **antes** del flip y la suite completa después |
| **Compatible con MSRV** | **sí, siempre**: la edición está estable desde 1.85 y la MSRV declarada es 1.100 (`Cargo.toml:16`, `rust-toolchain.toml` → `1.100.0`). Ninguna parte de esta migración necesita subir la MSRV |
| **Bloqueo de plataforma** | el brazo `cfg(windows)` del #1 es **ciego** a todo gate Linux (`scripts/check_windows_platform.sh` lo cubre y es el único camino); `cargo fix --edition` sin `--all-features` no ve `cfg(feature = …)` ni ese brazo |

## Orden de trabajo sugerido

Cada paso es un commit propio y verde. Los pasos 1 y 2 no cambian la edición: son trabajo
**recuperable en cualquier momento** y no consumen el "marker" de migración.

0. **Medir sin migrar** (0 commits). `RUSTFLAGS="-W rust_2024_compatibility -W tail-expr-drop-order"`
   + los 4 comandos del gate. Guardar el informe de warnings en `evidence/`. Los 13 *no-ops* de este
   veredicto se confirman o se refutan acá, por el compilador y no por CodeDB.
1. **Pagar el #8** (ADR de decisión: helpers `*_locked` vs `#[allow]` de archivo). Commit aislado,
   `cargo nextest run -p webfang_test_utils`. Nada más depende de esto.
2. **Adoptar el barrido como gate permanente**: `rust_2024_compatibility` como `warn` explícito en
   `[workspace.lints.rust]` mientras dure la migración. Convierte el paso 0 en vigilancia: cualquier
   código nuevo que reintroduzca un patrón 2021 falla la revisión, no el flip.
3. **Limpiar los efectos colaterales**: literal de `.github/workflows/ci.yml:224`, borrar el
   `default-features` redundante de `webfang_test_utils/Cargo.toml:17`, y `cargo tree -e features`
   antes/después como prueba.
4. **El flip, atómico**: `edition = "2024"` + `resolver = "3"` en `crates/…`/raíz en **un** commit
   (la guía y `evidence/mig-2026-01/PRD-v2.md` §B7 coinciden: un flip por lotes deja miembros con
   dos semánticas de patrón). Después, `cargo fix --edition --all-targets --all-features` para
   recoger lo que el compilador quiera insertar, **y revisar el diff línea por línea**: cada `unsafe`
   insertado necesita su justificación, el compilador demuestra que compila, no que la invariante se
   sostenga.
5. **Gate completo, con `--all-features` obligatorio**: `cargo check`, `clippy --all-targets
   --all-features -- -D warnings …`, `fmt --check`, `doc` con `RUSTDOCFLAGS=-D warnings`,
   `cargo nextest run`, `scripts/check_windows_platform.sh`, `bash scripts/ci_fast_gate.sh` leyendo
   su informe de cobertura de lane.
6. **Auditoría dirigida de orden de drop** (el paso que ningún lint da). Revisar los sitios con guard
   en posición final; si aparece un `tail_expr_drop_order` en el paso 0, el lint ya dijo dónde.
7. **Reformateo de `style_edition`, en commit separado** — ruido de diff mezclado con un cambio de
   semántica es lo que hace imposible revisar el paso 4.
8. **Después** (no durante): borrar los `use std::future::Future;` redundantes y empezar a usar
   `let`-chains donde el anidamiento lo pida.

## Qué NO es una decisión de esta migración

- **Never type fallback.** Desde 1.100 el fallback es `!` en **todas** las ediciones: el riesgo ya
  está activo hoy y adoptar 2024 no lo cambia. No es un ítem del flip.
- **`Infallible` = `!`** (1.100): cambio de identidad de tipo sobre código existente, también
  independiente de la edición. Dueño: `stdlib-*` / `errores-lints-unsafe`.
- **`static mut` → sincronización real.** Aquí no hay `static mut`; si apareciera, la decisión
  (¿`&raw const` o `OnceLock`?) es de `async-concurrencia`, no de este tema.
- **`cargo fix` sin `--edition`.** Desde 1.89 la selección de targets cambió y la ayuda de 1.100
  todavía dice `(default)`: las dos fuentes se contradicen. Pasar `--all-targets` **siempre** de
  forma explícita hace que el checklist no dependa de cuál gane.
- **Subir MSRV.** `1.100 >= 1.85`; nada del paquete 2024 la mueve.

## Nota de método y límites de esta revisión

- Citas de código: `codedb word|search|callers|read` sobre la raíz absoluta del worktree. Cuando una
  búsqueda devolvió 0 coincidencias en `crates/`, **eso es la evidencia** (`search --regex` de
  CodeDB es trigram-based y de una sola línea: un patrón partido en dos líneas puede escapar al
  conteo). El paso 0 del plan existe justamente para que el compilador, no CodeDB, tenga la última
  palabra.
- Todo lo verificado con `rustc 1.100.0` se compiló en un directorio temporal fuera del worktree
  (`/tmp/edprobe-rv.*`); el repositorio no se modificó.
- Referencia cruzada: `evidence/mig-2026-01/{PRD-v1,PRD-v2,AUDIT-2026-11-16}.md` documenta una
  planificación anterior de esta misma migración sobre `1.91`/`8.0.2`. Coincide en los hechos que
  re-medí (edición heredada 5/5, `static mut` 0, `gen` 0, el orden correcto del flip atómico) y
  difiere en los contadores (`env::set_var` 25 → hoy 15 crudas + 10 envueltas; `#[allow(unsafe_code)]`
  9 → 10). Los contadores del PRD son de otro SHA: **no se citan como evidencia**, sólo como
  precedente de que el eje del problema ya se conocía.
