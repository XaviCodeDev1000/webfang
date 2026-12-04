# REVIEW-BRIEF — Fase 2 de la misión "Rust Delta"

Complemento del `BRIEF.md` (léelo también). Aquí solo lo específico del reviewer.

## 0. Tu trabajo en una frase

Lees lo que el investigador de tu tema escribió en `research/<tema>/` y decides, **contra el
código real de webfang**, si cada novedad se adopta, se evalúa o se ignora.

## 1. Prohibición dura: cómo buscar en el código

`AGENTS.md` **prohíbe** `rg`/`grep`/`find`/`cat`/`Read` sobre código fuente de Rust. Usa el CLI de
CodeDB con la raíz absoluta:

```bash
codedb /home/xavi/Projects/Rust/webfang word <identificador>     # ¿existe el símbolo?
codedb /home/xavi/Projects/Rust/webfang search "<texto>"         # full-text con líneas
codedb /home/xavi/Projects/Rust/webfang callers <symbol>         # usos
codedb /home/xavi/Projects/Rust/webfang symbol <name> --body     # definición + cuerpo
codedb /home/xavi/Projects/Rust/webfang read <path> -L FROM-TO   # fragmento exacto
codedb /home/xavi/Projects/Rust/webfang outline <path>           # símbolos de un archivo
codedb /home/xavi/Projects/Rust/webfang file <fuzzy-name>
```

- `rg` **sí** está permitido sobre `evidence/`, sobre `Cargo.toml`/`*.yml`/`*.sh` (configuración y
  CI no son código fuente). Ante la duda, usa CodeDB.
- Si CodeDB devuelve cero coincidencias, esa **es** tu evidencia: `evidencia: CodeDB sin
  coincidencias en crates/ (word/search)` → veredicto `IGNORAR`.
- Nunca inventes un `archivo:línea`. Toda cita debe salir de una salida real de CodeDB.

## 2. Orientación

`_raw/CODEMAP.md` mapea directorios y cuenta archivos por módulo. Úsalo para saber **dónde**
buscar antes de buscar. No lo cites como evidencia.

## 3. Criterios de veredicto

| veredicto | cuándo |
|---|---|
| `ADOPTAR` | hay código concreto que cambia, el cambio es acotado y el beneficio es real (menos código a mano, menos allocs, menos riesgo). Cita el archivo y el símbolo afectado. |
| `EVALUAR` | aplica pero exige decisión de diseño, migración amplia o medición previa; o el beneficio depende de un perfil de uso que hay que confirmar. |
| `IGNORAR` | webfang no tiene código afectado, o la novedad no cambia nada para este proyecto, o es nightly/`-Z`. |

`estado actual en webfang`: `no usa` | `usa parcialmente` | `reimplementa a mano`.
`reimplementa a mano` es el veredicto más valioso: existe un helper propio que la std ya cubre.

## 4. Escalas

- `esfuerzo`: **S** = 1 archivo, <50 líneas · **M** = varios archivos o refactor local ·
  **L** = cruza capas o módulos.
- `riesgo`: **bajo** = cambio local con tests · **medio** = toca shared code, comportamiento
  existente o contrato interno · **alto** = toca red, seguridad, persistencia o contrato público.
- `compatible con MSRV actual`: **siempre `sí`** en esta ventana (MSRV declarada = 1.100 =
  toolchain local). Solo escribe `requiere subirla a 1.xx` si la característica es posterior a
  1.100 o nightly.

## 5. Regla del caso límite

La novedad existe pero webfang no tiene código afectado → `IGNORAR`, evidencia "CodeDB sin
coincidencias", **sin** propuesta de cambio. No rellenes una recomendación para no dejar el
archivo vacío.

## 6. Esquema de salida (una recomendación por novedad relevante)

```
### <nombre> (1.xx)
- veredicto: ADOPTAR | EVALUAR | IGNORAR
- estado actual en webfang: no usa | usa parcialmente | reimplementa a mano
- evidencia: archivo:línea (≥1)
- beneficio: <perf/seguridad/arquitectura/lógica, medible si es posible>
- esfuerzo: S | M | L | riesgo: bajo | medio | alto
- compatible con MSRV actual: sí | requiere subirla a 1.xx
- cambio propuesto: <resumen de 1-3 líneas>
```

Escribe `review/<tema>/<version>.md` por cada versión que tenga fichas en `research/<tema>/`.
Si una versión no trae novedades relevantes, escribe el archivo con
`Sin novedades que revisar en esta versión.` y sigue.

## 7. Límites

Solo escribes en `review/<tema>/`. **No modificas código, ni `MANIFEST.md`, ni `SUMMARY.md`, ni
`research/`.** Registra tu avance en `review/<tema>/_status.md`.
