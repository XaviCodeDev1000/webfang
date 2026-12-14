# Worktree bootstrap entrypoint — Fase 5 de #3577

Objective: un único entrypoint seguro que crea + bootstrappea un worktree (humans y agents).
Branch: `chore/worktree-bootstrap-entrypoint` · Delivery: un PR, diff <400 líneas o `size:exception` · Runners: `bash scripts/tests/test_batch_branch_bootstrap.sh`, `bash scripts/tests/test_worktree_add.sh`

## Specs

- S1: "`worktree_bootstrap.sh`": artefacto completo de 5 líneas —suma `PATH_add $HOME/.local/share/mbx/bin`—, copia best-effort con `cp -n` el `.env` de `main` (salta si está ausente, nunca sobreescribe), `direnv allow` solo cuando `direnv` está en `PATH` (la ausencia nunca hace fallar).
- S2: "`worktree_add.sh` (nuevo)": entrypoint único `scripts/worktree_add.sh <abs-sibling> -b <type/desc> [base-ref]`; rehúsa con motivo nombrado y antes de tocar git todo placement/identidad inválido —ruta dentro del repo, `/tmp`, ruta existente, rama/directorio que no calzan, rama sucia/duplicada—; compone producer + guards sin duplicar; wrapper explícito, no hook `post-checkout`.
- S3: Harnesses afirman estado resultante: pin 5 líneas, `cp -n` preservando `.env` existente, skip sin `direnv`, idempotencia `cksum`, refusals de árbol ajeno y `$TREE` literal retenidos; `test_worktree_add.sh`: camino feliz en repo scratch + refusals.
- S4: Skill + `AGENTS.md`: "`webfang-worktree-ops` pasa a invocar el wrapper como único bootstrap"; `references/sources.md` registra el entrypoint; `AGENTS.md` § Worktree policy lo nombra en una línea. El camino `ci_batch_branch.sh` sigue válido (llama al producer directo).
- S5: PR #3610 no resuelve #3606 (verificado: `Refs #3606 (distinct follow-up…)`; sin runner ni gate) — fuera de esta fase.

## Tasks

- [x] T1 Producer 5 líneas + `cp -n` `.env` + `direnv allow` condicional (S1) — inline
- [x] T2 `scripts/worktree_add.sh` entrypoint + verificación (S2) — inline
- [x] T3 Harnesses bootstrap + worktree_add (S3) — inline
- [x] T4 Skill v1.6 + sources.md + línea AGENTS.md (S4) — inline
- [ ] T5 PR `Closes #3605` (Fase 5 de #3577) + merge-when-green — inline

## Log

- L1 (2026-12-15): "- primero  revisa la pr #3610 si no soluciona ya el problema de la Issue #3606 creada por nosotros\n- luego arrancamos con la Fase 5 de #3577". Previo: "vamos a incluir todo en la issue #3605 asi creamos la solucion optima y defenitiva para todos los proximos sesiones y  automatizarlo todo de manera segura y bien planeada tanto para humanos que para agentes"; #3605 consolidada en #3577 Fase 5 por triage.
- L2: PR #3610 revisada — no resuelve #3606 (su body lo declara; diff sin runner/gate, sin `audit.rs`/`unix_sockets.rs`). #3606 vive en #3611 Fase 2.
- L3: Worktree `chore-worktree-bootstrap-entrypoint` creado desde `origin/main` `490b358b8` (merge #3601), bootstrapeado e índices verificados (codegraph/codedb/gate en verde).
- L4 (2026-12-15): Implementación T1–T4. RED observado en harness del producer (5 líneas, copia `.env`). GREEN: `test_batch_branch_bootstrap.sh` 16/16, `test_worktree_add.sh` 15/15, `test_target_isolation_envrc.sh` PASS, shellcheck limpio en los 4 scripts tocados; producer re-corrido sobre este árbol: byte-idéntico, `.env` propio preservado, `direnv allow` ejecutado. Diff >400 líneas → `size:exception` declarado (épica: 1 fase = 1 PR).
- L5 (2026-12-15): Commit `d3000d877` (hooks: 8 static guards OK), PR #3614 abierta contra `main` (`Closes #3605`, Fase 5 de #3577). Pendiente: CI + merge-when-green.
