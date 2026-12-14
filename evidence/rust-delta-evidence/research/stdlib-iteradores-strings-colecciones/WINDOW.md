# stdlib-iteradores-strings-colecciones — ventana 1.81 → 1.100

Colecciones, `String`/`&str`, iteradores y combinatoria de `Option`/`Result`.
Complementa `research/stdlib-apis/` (que cubre además `Path`, tiempo y red).

### `get_disjoint_mut` para slice y `HashMap` (1.86)
- versión: 1.86 | estado: estable | edición: no aplica
- fuente: https://doc.rust-lang.org/stable/std/collections/struct.HashMap.html#method.get_disjoint_mut
- qué cambia: acceso mutable simultáneo a índices/claves distintos en una sola llamada,
  devolviendo `Result` si se repiten; evita `split_at_mut` y los `entry` encadenados.
- ejemplo mínimo:
  ```rust
  let [a, b] = map.get_disjoint_mut(["example.com", "other.org"])?;
  ```
- categoría: lógica
- relevancia para un crawler/scraper async: alta — actualizar dos entradas del estado del
  crawl (host y URL) sin bloquear el mapa ni clonar.
- confianza: alta

### `Vec::pop_if` (1.86)
- versión: 1.86 | estado: estable | edición: no aplica
- fuente: https://doc.rust-lang.org/stable/std/vec/struct.Vec.html#method.pop_if
- qué cambia: extrae el último elemento solo si cumple el predicado.
- ejemplo mínimo:
  ```rust
  while let Some(url) = frontier.pop_if(|u| u.ready_at <= now) { /* ... */ }
  ```
- categoría: ergonomía
- relevancia para un crawler/scraper async: media — fronteras LIFO con condición de madurez.
- confianza: alta

### `Vec::extract_if` (1.87)
- versión: 1.87 | estado: estable | edición: no aplica
- fuente: https://doc.rust-lang.org/stable/std/vec/struct.Vec.html#method.extract_if
- qué cambia: drena los elementos que cumplen el predicado y los entrega como iterador, en una
  pasada.
- ejemplo mínimo:
  ```rust
  for stale in queue.extract_if(|q| q.expires_at <= now) { audit(stale); }
  ```
- categoría: ergonomía
- relevancia para un crawler/scraper async: media
- confianza: alta

### `uN::is_multiple_of` (1.87)
- versión: 1.87 | estado: estable | edición: no aplica
- fuente: https://doc.rust-lang.org/stable/std/primitive.usize.html#method.is_multiple_of
- qué cambia: predicado sin división por cero para alineaciones y tamaños de bloque.
- ejemplo mínimo:
  ```rust
  if len.is_multiple_of(BLOCK) { /* ... */ }
  ```
- categoría: ergonomía
- relevancia para un crawler/scraper async: media
- confianza: alta

### `<[T]>::as_chunks` (1.88)
- versión: 1.88 | estado: estable | edición: no aplica
- fuente: https://doc.rust-lang.org/stable/std/primitive.slice.html#method.as_chunks
- qué cambia: chunks de tamaño constante en el tipo, más el resto, sin `try_into` por elemento.
- ejemplo mínimo:
  ```rust
  let (blocks, tail) = bytes.as_chunks::<16>();
  ```
- categoría: ergonomía
- relevancia para un crawler/scraper async: media — decodificación de blobs y hashing.
- confianza: alta

### `str::floor_char_boundary` / `ceil_char_boundary` (1.91)
- versión: 1.91 | estado: estable | edición: no aplica
- fuente: https://doc.rust-lang.org/stable/std/primitive.str.html#method.floor_char_boundary
- qué cambia: redondeo de un offset de bytes al límite de carácter más cercano.
- ejemplo mínimo:
  ```rust
  let cut = s.floor_char_boundary(max_bytes);
  ```
- categoría: lógica
- relevancia para un crawler/scraper async: alta — recortes por presupuesto de bytes en URLs y
  nombres de archivo.
- confianza: alta

### `str::substr_range` / `strip_circumfix` (1.98)
- versión: 1.98 | estado: estable | edición: no aplica
- fuente: https://doc.rust-lang.org/stable/std/primitive.str.html#method.substr_range
- qué cambia: posición de un subslice dentro de la cadena, y eliminación de un par de
  delimitadores (`<…>`, `(…)`, `[…]`) en una llamada.
- ejemplo mínimo:
  ```rust
  let (open, close) = haystack.substr_range(needle)?;
  let inner = text.strip_circumfix('(', ')').unwrap_or(text);
  ```
- categoría: ergonomía
- relevancia para un crawler/scraper async: media — extracción de texto entre delimitadores y
  localización de coincidencias sin índice manual.
- confianza: alta

### `String::from_utf8_lossy_owned` (1.99)
- versión: 1.99 | estado: estable | edición: no aplica
- fuente: https://doc.rust-lang.org/stable/std/string/struct.String.html#method.from_utf8_lossy_owned
- qué cambia: decodifica consumiendo el `Vec<u8>`: sin copia si es UTF-8 válido, y reescritura
  in situ si no.
- ejemplo mínimo:
  ```rust
  let html = String::from_utf8_lossy_owned(body);
  ```
- categoría: perf
- relevancia para un crawler/scraper async: alta — cada cuerpo descargado pasa por aquí.
- confianza: alta

### `str::trim_prefix` / `trim_suffix` (1.100)
- versión: 1.100 | estado: estable | edición: no aplica
- fuente: https://doc.rust-lang.org/stable/std/primitive.str.html#method.trim_prefix
- qué cambia: quita el prefijo/sufijo si está presente y devuelve el resto (no `Option`), útil
  para cadenas de normalización.
- ejemplo mínimo:
  ```rust
  let host = raw.trim_prefix("www.").trim_suffix('.');
  ```
- categoría: ergonomía
- relevancia para un crawler/scraper async: alta — normalización de hosts y rutas donde el
  prefijo puede no estar.
- confianza: alta

### `Option::map_or_default` / `bool::ok_or` (1.98)
- versión: 1.98 | estado: estable | edición: no aplica
- fuente: https://doc.rust-lang.org/stable/std/option/enum.Option.html#method.map_or_default
- qué cambia: `map_or_default(f)` sustituye `map_or(Default::default(), f)`; `bool::ok_or(e)`
  convierte un predicado en `Result`.
- ejemplo mínimo:
  ```rust
  let len = meta.map_or_default(|m| m.len());
  let body = present.ok_or(ScraperError::MissingBody)?;
  ```
- categoría: ergonomía
- relevancia para un crawler/scraper async: baja-media
- confianza: alta

### `Vec::into_parts` / `from_parts` (1.99)
- versión: 1.99 | estado: estable | edición: no aplica
- fuente: https://doc.rust-lang.org/stable/std/vec/struct.Vec.html#method.into_parts
- qué cambia: descomposición/recomposición sin `unsafe` de puntero/len/capacidad.
- ejemplo mínimo:
  ```rust
  let (ptr, len, cap) = buf.into_parts();
  ```
- categoría: seguridad
- relevancia para un crawler/scraper async: baja
- confianza: alta
