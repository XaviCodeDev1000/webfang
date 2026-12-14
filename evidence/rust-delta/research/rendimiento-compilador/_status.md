# Estado — tema `rendimiento-compilador`

Ventana: 1.81 → 1.100 (20 versiones). Fuente: `evidence/rust-delta/_raw/versions/*.md`
(copia cruda de `rust-lang/rust` `RELEASES.md`). Fase 1 (investigación) — sin mediciones
ni lectura del código de webfang (eso es Fase 2/3).

| versión | estado | fichas | notas |
|---|---|---|---|
| 1.81 | procesada | 3 | driftsort/ipnsort, deprecación `-C inline-threshold`, límite de tamaño de tipo |
| 1.82 | procesada | 2 | LLVM 19; nueva `binary_search` |
| 1.83 | procesada | 2 | deprecación `-C soft-float`; LLVM externo ≥ 18 |
| 1.84 | procesada | 3 | aviso de ABI con `-C target-feature`; fin de `-Zprofile` (PGO estable intacto); LSX en LoongArch |
| 1.85 | procesada | 2 | LTO de C/C++ en el build oficial x86_64-linux; fin de `-Zpolymorphize` |
| 1.86 | procesada | 3 | `-O` = `opt-level=3`; rustc AArch64 con ThinLTO+PGO ("hasta 30%", cita de la nota); receta ThinLTO+PGO |
| 1.87 | procesada | 2 | LLVM 20; SSE2 obligatorio en i686 |
| 1.88 | procesada | 3 | `-Cdwarf-version`; `hint::select_unpredictable`; LLVM externo ≥ 19 |
| 1.89 | procesada | 3 | frame pointers por defecto en aarch64/Apple; target features AVX-512 y hash; features LoongArch |
| 1.90 | procesada | 2 | `lld` por defecto en x86_64-linux; musl Tier 3 dinámico |
| 1.91 | procesada | 2 | LLVM 21; features `sse4a`/`tbm` |
| 1.92 | procesada | 4 | fin del volcado de args en PDB (builds incrementales); unwind tables con `panic=abort`; `Iterator::eq` especializado; LLVM externo ≥ 20 |
| 1.93 | procesada | 3 | `-C jump-tables` estable; fin de la especialización de `Copy` en std (posibles regresiones); features s390x |
| 1.94 | procesada | 3 | 29 features RISC-V; intrínsecos fp16; `annotate-snippets` |
| 1.95 | procesada | 4 | LLVM 22; `str::contains` vectorizado en aarch64; `hint::cold_path`; `--remap-path-scope` |
| 1.96 | procesada | 4 | `BTreeMap::append` optimizado; `-Csoft-float` eliminado; link relaxation LoongArch; LLVM externo ≥ 21 |
| 1.97 | procesada | 3 | v0 mangling por defecto; features varias; encoding de `enum`s `repr(Rust)` |
| 1.98 | procesada | 3 | `NumBuffer`/`format_into`; fast path de `derive(Ord)`; CRC de LoongArch |
| 1.99 | procesada | 4 | LLVM 23; `RangeInclusive`; `-Ctarget-cpu` como target-modifier; sPIE por defecto |
| 1.100 | procesada | 6 | **`-Cprofile-sample-use` estable**; `min`/`max` y `Ord`; ABI Rust x86 con SSE; ABI ARM como error duro; corrección `+d32` ARMv7; error SSE/AVX en softfloat |

Total: **20/20 versiones procesadas, 61 fichas**. Ninguna versión quedó sin novedades.

## Decisiones de propiedad aplicadas

- **Sí es de este tema:** flags y opciones de codegen (`-C …`), actualizaciones de LLVM,
  defaults de compilación que cambian el binario, PGO/BOLT/LTO, target features y
  `-Ctarget-cpu`, y mejoras de rendimiento en runtime de std (sort, `binary_search`,
  `str::contains`, `fmt`/`NumBuffer`, `BTreeMap`, `RangeInclusive`, `Iterator::eq`).
- **No es de este tema (se dejó fuera a propósito):** lints de clippy y sus grupos, cambios de
  `cargo` (resolver, perfiles, `build.build-dir`, incremental-off en CI, cooldowns), rustdoc
  (incluida su mejora de 20–40%), tests/nextest, MSRV, y APIs nuevas sin efecto de rendimiento
  declarado. Las features de target con dueño más natural en `lenguaje-tipos-traits`
  (p. ej. `#[target_feature]` en funciones seguras, 1.86) se registraron allí, no acá.
- **Marcado `-Z` (no adoptable) cuando corresponde:** `-Zpolymorphize` (1.85, eliminado),
  `-Zprofile` (1.84, eliminado; los flags estables de PGO siguen vigentes),
  `-Zno-jump-tables` (1.93, reemplazado por `-C jump-tables` ya estable).

## Cifras: disciplina

Sólo se citó un porcentaje, y es textual de la nota primaria: 1.86, build oficial de rustc para
AArch64 Linux con ThinLTO + PGO, "up to 30% faster" (PR #133807). No hay otras cifras en
`RELEASES.md` para este tema; cualquier speedup aplicado a webfang exige medición propia en
Fase 2/3.

## Pendiente fuera de alcance de Fase 1

- Medir el efecto real en webfang de: `lto = "thin"` + `-Cprofile-sample-use`,
  `-C target-cpu=native`, y `hint::cold_path` en caminos de error. Requiere Fase 2/3.
- Confirmar contra el PR/blog de release cualquier cifra adicional que se quiera afirmar sobre
  1.90 (`lld`) o 1.99 (sPIE); la nota de release no las publica.
