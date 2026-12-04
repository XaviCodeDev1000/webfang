# Estado — stdlib-iteradores-strings-colecciones (Fase 2, review)

Tema: iteradores y adaptadores, `String`/`&str`/`char`/UTF-8, `std::fmt`/`Display`,
`Vec`/`HashMap`/`BTreeMap`/`VecDeque`/`BinaryHeap`.

Ventana revisada: **1.81 → 1.100, 20/20 versiones.** Insumo:
`../../research/stdlib-iteradores-strings-colecciones/`.

| | cantidad |
|---|---|
| fichas revisadas | **89** |
| bloques de veredicto | **89** (ninguna ficha se desdobla) |
| ADOPTAR | **4** |
| EVALUAR | **4** |
| IGNORAR | **81** |

**Discrepancia de recuento:** el enunciado de la tarea dice 82 fichas; el recuento real de los 20
archivos de `research/` (contando encabezados `### `) es **89**, y el `_status.md` de Fase 1
también dice 89. 82 es el acumulado hasta 1.99. No lo corrijo: `research/` es de solo lectura en
esta fase.

## La regla que explica 81 de 89 IGNORAR

`Cargo.toml` raíz declara `rust-version = "1.100"` y el toolchain local es `1.100.0`: **toda la
ventana ya está compilada en este árbol**. Consecuencia dura: una novedad de la std sólo es
accionable si (a) existe en el árbol un helper escrito a mano que la std ya cubre
(`reimplementa a mano`), o (b) existe una necesidad real sin API. Todo lo demás es invisible:

1. **Habilitaciones `const`** (1.83, 1.86, 1.87, 1.89, 1.90, 1.91, 1.92, 1.97): el árbol no tiene
   tablas `const` de bytes ni `const fn` de validación, así que no hay consumidor. 8 fichas.
2. **`impl Default`/`Clone`/`FusedIterator`/`IntoIterator` nuevos sobre iteradores** (1.82, 1.83,
   1.89, 1.97, 1.99): CodeDB `word IterMut` → 0 y `word Fuse` → 0: ningún struct guarda un
   iterador como campo, así que no hay `derive(Default)` que desbloquear.
3. **Rendimiento automático** (driftsort 1.81, `binary_search` 1.82, `eq` `TrustedLen` 1.92,
   `contains` neon 1.95): sin línea que tocar; el árbol ya recibe la mejora por compilar con 1.100.
4. **API de FFI / allocator / punteros crudos** (1.84 `CString`, 1.93/1.99 `into_raw_parts`,
   1.100 `Allocator`): CodeDB `word CString` → 0, `word into_raw_parts` → 0, `word with_hasher` → 0.
   El árbol no entrega buffers a `extern`.
5. **Cambios de escapado de `Debug` y saltos de Unicode** (1.83, 1.94, 1.98, 1.99, 1.100): ya
   absorbidos por los snapshots generados con 1.100; como acción no queda nada, sólo el riesgo de la
   próxima subida de toolchain (una ficha EVALUAR de 1.100 propone hacerlo comprobable).

## Top 5

1. **ADOPTAR — `String::from_utf8_lossy_owned` elimina una copia por página.**
   `crates/webfang_core/src/infrastructure/downloader/obscura_downloader/mod.rs:443` hace
   `String::from_utf8_lossy(&out_bytes).to_string()`: el `.to_string()` copia **siempre** el cuerpo
   renderizado (hasta `max_page_bytes`, 50 MiB), incluso cuando los bytes son UTF-8 válido y
   `Cow::Borrowed` no copiaría nada. `out_bytes` es propio y no se reusa. Segundo sitio:
   `crates/webfang_core/src/infrastructure/bridge.rs:136` sobre
   `DownloadedResource.bytes: Vec<u8>` (`crawler/resource_downloader.rs:93`), donde además el `Vec`
   queda retenido mientras corre el cleaner. Esfuerzo S, riesgo bajo. (1.99)
2. **ADOPTAR — `str::trim_prefix`/`Path::trim_prefix` sustituyen cinco
   `strip_prefix(..).unwrap_or(original)`.**
   `adapters/url_path.rs:74`, `application/resume.rs:41`, `cli/args/crawler.rs:142`,
   `cli/preflight/js_strategy.rs:340`, `infrastructure/obsidian/uri.rs:276`. El patrón obliga a
   nombrar el original dos veces y su error clásico —`unwrap_or("")`— **borra** el valor; en
   normalización de host (`www.`) eso es un dato perdido, no un cosmético. Esfuerzo S (5 líneas),
   riesgo bajo. (1.100)
3. **ADOPTAR — `str::floor_char_boundary` reemplaza el bucle de recorte de MCP.**
   `crates/webfang_mcp/src/mcp_server/provenance.rs:180-182`:
   `while !neutralized.is_char_boundary(end) { end -= 1 }`. Corre sobre **cada** resultado de
   herramienta MCP que supera el tope, y el propio archivo ya tiene el test que fija el contrato
   (`provenance.rs:440-446`). Esfuerzo S, riesgo bajo. (1.91)
4. **ADOPTAR — `f64::total_cmp` en los cuatro comparadores de orden.**
   `infrastructure/crawler/sitemap_parser/xml_core.rs:178-185` y
   `infrastructure/crawler/batch_processor.rs:57-64` (mismo comparador duplicado, `priority:
   Option<f64>`), `application/vault_search.rs:196-200` y
   `infrastructure/scraper/dom_inspector.rs:212` (`score: f64`). Todos son
   `partial_cmp(..).unwrap_or(Ordering::Equal)`, que con `NaN` **no define un orden total**: es
   exactamente lo que driftsort/ipnsort (1.81) detectan y castigan con panic dentro de la tarea que
   ordena. Esfuerzo S, riesgo medio (cambia dónde cae `NaN`), MSRV sí (`total_cmp` desde 1.62).
   (1.81)
5. **EVALUAR — `assert_matches!` en tests nuevos, no migración masiva.**
   42 sitios `assert!(matches!(..))` en `crates/`, con el mensaje reescrito a mano porque la macro
   no lleva el valor (`application/error_mapping.rs:118`, `infrastructure/text_chunker.rs:228`).
   La macro no está en el prelude (necesita `use std::assert_matches;`), y migrar 42 sitios en ~30
   archivos de test ensancha cualquier diff sin cambiar comportamiento: regla para tests nuevos,
   migración oportunista. (1.96)

Ordenar el top 5 por impacto: el (1) es el único que ahorra memoria y CPU por página en producción;
(2) y (3) son correcciones de calidad de dato/código acotadas; (4) es un panic latente; (5) es
política de tests.

## Hallazgos colaterales (fuera del veredicto, para el orquestador)

- **`--max-chars` del cleaner mezcla caracteres y bytes.**
  `crates/webfang_core/src/infrastructure/text_chunker.rs:159` compara `rest.chars().count()` con
  `max_chars`, y `:166-174` corta con `if idx >= max_chars` donde `idx` es un **índice de bytes**.
  El contrato documentado es "chunk-rejection budget in characters"
  (`infrastructure/semantic_cleaner.rs:48`). Para texto ASCII los dos
  números coinciden; para texto multibyte no. No es una novedad de la std (por eso no entra en
  ningún veredicto) y no tiene que ver con `floor_char_boundary`, que aquí no aplica: el bucle de
  `split_oversized` **redondea hacia abajo con preferencia de palabra** (`:171-180`), no "al índice
  más cercano".
- **Mensaje en español en producción.**
  `crates/webfang_core/src/infrastructure/persistence/sqlite/blob.rs:39`
  (`"vector BLOB corrupto: longitud {} no es múltiplo de 4"`), contra la regla "English only" de
  `AGENTS.md`. Ajeno a este tema; lo reporto porque lo encontré al verificar `as_chunks` (1.88).
- **BTreeMap::append (1.93/1.96): sin uso, y con la nota de release sin resolver.**
  Ninguna llamada a `BTreeMap::append` en `crates/` (los 13 `.append(` son `OpenOptions::append` o
  `Vec`/`VecDeque::append`), así que la discrepancia queda documentada pero inerte. Si algún día se
  adopta: la release de 1.93 dice "not update existing keys" y el investigador observó en 1.100 que
  **gana el valor del origen**; hay que releer rust-lang/rust#145628 antes de apoyarse en el texto.
- **`content_type` no se lee en el camino de limpieza.**
  `infrastructure/bridge.rs:171-174` lo declara decisión explícita ("verified: `content_type` is
  never read"), mientras el decodificador único del crate
  (`domain/body_cap.rs:37-40`, `encoding_rs`) aplica charset en los lectores acotados. No es un
  defecto introducido por una novedad de la std — lo anoto porque el ADOPTAR (1) toca esa misma
  línea y conviene que el dueño lo confirme en el mismo cambio.

## Verificación

- Cero `rg`/`grep`/`cat`/`Read` sobre `.rs`: todo el código se consultó con
  `codedb <worktree-abs> word|search|read|outline|symbol` (índice: `root` = este worktree,
  `head 23abe0f99761` = `23abe0f9`, el SHA de `main` declarado en `BRIEF.md`).
- Cero ejecuciones de build (`cargo` no se invocó): las afirmaciones sobre `target/` y perfil de
  build salen de `scripts/` y de `AGENTS.md`, no de un build.
- Cada `archivo:línea` de estos 20 archivos proviene de una salida real de CodeDB en esta sesión;
  los "sin coincidencias" son evidencia por sí mismos y están citados como tales.
