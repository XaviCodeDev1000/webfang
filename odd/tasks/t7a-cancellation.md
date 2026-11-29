# T7A — cancellation reaches fetch_inner, plus the second signal

Objective: prove with a RED gate that the cancellation token never reaches `WreqDownloader::fetch_inner`'s retry sleep, then thread it; add the second-signal forced exit with a structured interruption line. Issue #3140 (`status:approved` applied with explicit owner permission, 2026-11-29).

Branch: `fix/t7a-cancel-during-retry` @ `3ab24a31` (ff from `ca651ff3`). Delivery: one PR, red-first (S3: commit 1 = failing tests, commit 2 = fix; gate on the last commit). Test runner: `cargo nextest run --test behavioral` via `cargo nextest run --test <target>`; binary tests in `crates/webfang_core/tests/behavioral/cli/`, unix only.

## Specs

- **S1** (record, Tasks T7A, verbatim): "HYPOTHESIS restored as a RED gate: the cancellation token may not reach `WreqDownloader::fetch_inner`; the first RED test must prove that before changing `sleep_before_retry` via `select!` (HEAD: 29,1 s after SIGINT); then second signal forces exit and stderr interruption summary; coordinate #2948 and #2823 in `fetch_inner`".
- **S2** (lane-A dossier, verbatim): "a single signal must **not** exit immediately (the process keeps draining); two signals exit fast and print the structured interruption line. Without the first assertion the second is compatible with a process that kills itself on any signal."
- **S3** (record S3, verbatim): "El commit 1 añade el test que reproduce el hallazgo y falla. El commit 2 lo arregla." RED must fail for the defect's reason and no other.
- **S4** (record S6): real-binary tests stay in `crates/webfang_core/tests/`; resolve the binary with `Command::new(webfang_path())`, never `cargo_bin("webfang")`. Unix only; Windows and SIGHUP are declared LIMITS in the PR body, never pending work.
- **S5** (record S11): `docs/test-inventory.json` updated for every new test (regenerated via `python3 scripts/ci_test_inventory.py`, never hand-merged). Gates: `cargo check`, `cargo clippy --all-targets --all-features -- -D warnings -W clippy::cognitive_complexity -W clippy::too_many_lines`, `cargo fmt --all -- --check`, `env "RUSTDOCFLAGS=-D warnings" cargo doc --workspace --all-features --no-deps`, `bash scripts/ci_fast_gate.sh` with coverage read.
- **S6** (record S18): structured `tracing`; no bare `warn!`/`eprintln!` on error paths. The interruption line is a structured `tracing` event with the signal name.
- **S7** (lane-A dossier, pre-decisions, do not re-litigate): `--shutdown-grace` OUT; partial commit of pages captured during discovery OUT (T4B's no-silent-page-loss guarantee); exit codes 130/143 OUT (T7B, owner decision D3); RecordStore interruption marker OUT (PR-9); `CHANGELOG.md` OUT. Never wrap the whole future in the caller to get cancellation: that loses the drain of the item in flight. The token is threaded to the sleep, or passed into the downloader — decide which and say why.
- **S8** (S12 fetch guard chain binding): the retry ladder keeps its order: retry classification before body read; report the last observed status when retries end, never a hardcoded one.
- **S9** (measured baseline, record HEAD): signal at 1.4 s, process alive 24.2 s more, four 8 s attempts, 29.1 s total. The test reproduces the shape: always-429 with `Retry-After: 8` (default `backoff_max_ms` = 10000 caps it at 8 s), `--max-retries 3` → three 8 s backoffs.

## Decisions (stated in the PR)

- Token **passed into the downloader** (field + `with_cancel_token` builder, pattern `with_ignore_waf`); `sleep_before_retry` selects on it. The `Downloader` trait is unchanged (consumed contract; every implementor would otherwise need the change).
- On cancelled backoff the retry loop **breaks**: the item concludes with the last observed status/error (transport branch: `last_error`; 429/5xx branch: `Http{last_status}` — `last_error` is `None` there). No new error variants; no further requests hit the server after cancellation (same semantics as `RateLimitCancelled` in pacing: the wait is abandoned, the work is not started).
- Second signal: a dedicated listener task in `ShutdownGuard::install()`, armed only after `token.cancelled()` (lazy registration: an early-registered stream would receive a copy of the FIRST signal and force an instant exit). On the second event: structured `warn!` line, then re-raise the delivered signal with `SIG_DFL` (unix, `libc`, SAFETY-commented — the process dies by the signal the operator sent; no webfang exit-code contract is created; T7B/D3 stays untouched). Registration-rejected degrade: no forced exit, drain continues (#509 pattern). Windows: `std::process::exit(1)` fallback, declared unverifiable.

## Tasks

- T1 · S1-S4, S9 · inline · RED: three binary tests in `signal_lifecycle_test.rs` (backoff-cut timing; single-signal drain non-immediacy; second-signal fast exit + line) + `docs/test-inventory.json` regenerated · commit RED
- T2 · S1-S3, S7-S9 · inline · GREEN: `WreqDownloader.cancel` field + `with_cancel_token`; `build_fetch_router` Static/Hybrid-L1 arms; `sleep_before_retry` `select!` + break; `ShutdownGuard` second-signal task + `force_exit`; unit-test adjustments · commit GREEN
- T3 · S5 · inline · full gate set + PR open (never merged by lane A) · commit

## Log

- L1 — Owner's lane order (verbatim fragments): "Sos la Lane A. Empezá por A0 (#3134) y no avances a A1 hasta reportarlo. Una misión a la vez, orden del dossier, superficies propias únicamente." After the A0 correction: "Arrancala, pero desde `main`"; owner decision: none for the entry hatch, T1B owns crash points. Then: "aplica tu status:approved tienes mi permiso" (#3140 approved 2026-11-29).
- L2 — Worktree fast-forwarded `ca651ff3` → `3ab24a31` ff-only; codedb reindexed (head matches); `.codegraph` present. Isolation guard: `reason=own-registered-target`.
- L3 — Exploration (CodeGraph): token plumbing exists through `DownloaderFactory::build(spec, cookie_bridge, cancel_token)` → `build_fetch_router(..., cancel_token, ...)`; Static arm and Hybrid-L1 drop it; Hybrid/Full governors receive it. `sleep_before_retry` (`wreq_downloader/retry.rs`) sleeps plain; both backoff call sites in `fetch_inner` funnel through it (transport branch and 429/5xx branch). `shutdown.rs` `wait_for_signal_from` ends after the first event; no second-signal listener exists.
