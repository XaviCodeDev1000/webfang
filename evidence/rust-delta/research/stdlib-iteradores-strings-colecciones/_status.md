# Estado — tema `stdlib-iteradores-strings-colecciones`

Ventana: Rust 1.81 → 1.100 (20 versiones). Fuente: `evidence/rust-delta/_raw/versions/*.md`
(copia de `rust-lang/rust/RELEASES.md`).

Propiedad: iteradores y adaptadores, `String`/`&str`/`char`/UTF-8, `std::fmt`/`Display`,
`Vec`/`HashMap`/`BTreeMap`/`VecDeque`/`BinaryHeap`/`String` como colección.
Fuera de alcance: `std::io`/net/fs/tiempo, `Option`/`Result` como contrato de error,
locks/atómicos, sintaxis y deprecaciones de edición (se referencian donde cruzan).

| versión | estado | fichas |
|---|---|---|
| 1.81 | completo | 3 |
| 1.82 | completo | 6 |
| 1.83 | completo | 6 |
| 1.84 | completo | 3 |
| 1.85 | completo | 2 |
| 1.86 | completo | 3 |
| 1.87 | completo | 7 |
| 1.88 | completo | 3 |
| 1.89 | completo | 4 |
| 1.90 | completo | 2 |
| 1.91 | completo | 7 |
| 1.92 | completo | 4 |
| 1.93 | completo | 6 |
| 1.94 | completo | 6 |
| 1.95 | completo | 2 |
| 1.96 | completo | 3 |
| 1.97 | completo | 2 |
| 1.98 | completo | 5 |
| 1.99 | completo | 8 |
| 1.100 | completo | 7 |

**Total: 20/20 versiones procesadas, 89 fichas.** Ninguna versión quedó vacía, así que no hay
archivo con la línea "Sin novedades relevantes para este tema en esta versión."

## Método

- Un archivo de versión leído por vez, en lotes de 3-5; salida escrita antes del lote siguiente.
- **Toda** firma y semántica marcada `confianza: alta` sin cita textual del release se comprobó
  compilando y ejecutando un programa contra `rustc 1.100.0` (no hay `fetch_content` disponible en
  esta sesión para contrastar `doc.rust-lang.org`, así que la verificación fue empírica contra la
  toolchain sancionada). Los ejemplos de cada ficha se compilaron y ejecutaron.
- Las fichas cuya firma no se pudo fijar (`BinaryHeap` con cota relajada, `next_if_map_mut`,
  `escape_debug`/`escape_debug_ext` de 1.98-1.99) quedan en `confianza: media` describiendo solo
  lo observado.
- Los ejemplos con `unsafe` (`char::from_u32_unchecked` 1.81, `into_raw_parts` 1.93,
  `into_parts` 1.99) llevan el comentario `SAFETY:` con su justificación y se compilaron.

## Hallazgos que corrigen expectativas (leer antes de la Fase 2)

1. **`Iterator::eq_by` sigue inestable en 1.100** (`E0658`, issue #64295) aunque la nota de 1.92
   especialice `eq{_by}`: solo `eq` es adoptable.
2. **`assert_matches!` no está en el prelude**: requiere `use std::assert_matches;`.
3. **`substr_range`/`subslice_range` son por identidad**, no por igualdad: un literal con el mismo
   texto devuelve `None`; y devuelven `core::range::Range<usize>`, no `std::ops::Range`.
4. **`NumBuffer` es genérico por tipo de entero** (`NumBuffer<u32>`, `NumBuffer<u8>`): no es un
   buffer universal.
5. **`VecDeque::retain_back` toma un `usize`**, no un predicado (a diferencia de `retain`).
6. **`str::split_off*` de 1.87 operan sobre la propia referencia al slice** (`let mut resto: &[u8]`),
   no sobre un `&mut [T]`: la forma de uso es `while let Some(x) = resto.split_off_first()`.
7. **`BTreeMap::append` (1.93 + 1.96)**: la nota de 1.93 ("not update existing keys") no coincide
   con lo observado en 1.100, donde en una clave repetida **gana el valor del origen**. Ficha
   marcada `confianza: media` con la discrepancia explícita.
8. **`extract_if` cambia de forma según la colección**: `Vec::extract_if(range, f)` (1.87),
   `HashMap::extract_if(f)` (1.88), `BTreeMap::extract_if(range, f)` (1.91).

## Candidatos de mayor impacto para un crawler/scraper async (para la Fase 2)

1. `String::from_utf8_lossy_owned` + `FromUtf8Error::into_utf8_lossy` (1.99) — decodificar el cuerpo sin copia.
2. `assert_matches!` (1.96) — tests de errores con mensaje útil.
3. `str::floor_char_boundary`/`ceil_char_boundary` (1.91) — truncar texto sin panic.
4. `Vec::push_mut`/`VecDeque::push_*_mut` (1.95) — acumular sin `last_mut().unwrap()`.
5. `core::fmt::NumBuffer` + `format_into` (1.98) y `fmt::from_fn` (1.93) — logging sin asignaciones.
6. `Peekable::next_if_map` (1.94) y `str::split_off*` (1.87) — tokenizadores por streaming.
7. `Vec::extract_if` / `HashMap::extract_if` / `BTreeMap::extract_if` (1.87/1.88/1.91) — separar lotes de una cola.
8. `[T]::as_chunks` (1.88), `[T]::array_windows` (1.94), `[T]::as_array` (1.93) — trocear buffers por tamaño fijo.
9. `iter::Repeat::last/count` ahora paniquea (1.92) — un cuelgue se vuelve un panic visible.
10. `get_disjoint_mut` (1.86) — dos entradas mutables del índice a la vez.
