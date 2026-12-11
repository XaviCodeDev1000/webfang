# Architecture Decision Records

> **One page, or it is not an ADR.** The operative rules live in
> [`AGENTS.md`](../../AGENTS.md). The reasoning behind any change lives in the body of its
> commit (`git log -1 --format=%b <sha>`). The discussion lives in its issue. A file in this
> directory records only the thing none of those three can: a decision **whose rejected
> alternatives must stay findable**.

## Status of this directory

The previous corpus (`0001` … `0023`, 21 files) was retired on 2026-11-28. It had become a
second, drifting source of truth: 85 citations by line number, a 40 KB audit masquerading as a
decision, an index that contradicted its own files, draft decisions indistinguishable from law,
and citation keys (`ADR-0010-A`, `ADR-0002`) that never existed as files.

Nothing was lost. The bytes are in the history:

```bash
git log --diff-filter=D --name-only --format='%h %ad' --date=short -- 'docs/adr/'
git show <sha>^:docs/adr/0004-onnx-local-removal.md
```

**Numbers `0001`–`0023` are spent and are never reused.** The next ADR is `0024`.

## Retired numbers — the record of a spent number

These numbers name decisions that were taken and whose records were retired here. This table is
where a citation resolves now: the `#3142` sweep repoints every `ADR-NNNN` citation in
`crates/**` to a source that still exists (a symbol, an `AGENTS.md` section, a gate script) or
replaces it with the fact itself, and a citation found in older history (a commit message, a
deleted comment, an older release) still resolves here, where the command above retrieves its
record. **These decisions bind nothing. The enforcing source of truth is
the next table.**

| Number | Decision |
| :--- | :--- |
| `0001` | Unify asset downloading in the adapters `Downloader` |
| `0002` | One declarative option surface (OptionsSpec) — cited in code as `ADR-002`; the file was never written |
| `0003` | OpenAI-compatible remote inference as the default AI path |
| `0004` | Retire local ONNX; remote embeddings as the only AI path |
| `0005`–`0008` | never used |
| `0009` | `PersistenceMode` input struct |
| `0010` | Strict intra-crate direction gate: hybrid ports + allowlist |
| `0010-A` | Addendum of `0010`: inline qualified-path detection (never a file) |
| `0011` | Tighten the allowlist: remove broad `infrastructure::` |
| `0012` | Roadmap to empty the intra-crate allowlist (`#994`) |
| `0012-B` | Corrected 10→2 allowlist plan — the one that was executed |
| `0012-B-RUNBOOK` | Measured operational state (not a decision) |
| `0013` | `StateStorePort`: domain seam over the legacy state store |
| `0014` | Persistence unification and the hybrid D3 commit point |
| `0015` | WAF detection stays on the infrastructure side |
| `0016` | Interruption/resume lifecycle |
| `0016-POST-LOAD-WAIT` | Post-load wait policy: network-idle default (F-52-b) |
| `0017` | `CrawlSession`: a single owner per run |
| `0018` | Egress strategy without third-party proxies — never accepted |
| `0019` | Boundedness lives in the capture sink |
| `0020` | Shared transport primitives for the OpenAI-compatible clients |
| `0021` | Explicit per-provider proxy for AI egress |
| `0022` | BoringSSL via `wreq` stays the TLS stack |
| `0023` | Disposition of five R4 resilience findings (`#3000`) |

## Where each current rule is enforced

This table routes; it never restates. The source of truth named in the right column is the
only thing that may change without this file changing.

| Decision | Enforced / recorded today |
| :--- | :--- |
| Clean Architecture layering, inward only | `AGENTS.md` § *Intra-crate layers*; `scripts/check_intra_crate_direction.sh` |
| Intra-crate direction allowlist | `scripts/check_intra_crate_direction_allowlist.txt` — the file is the source of truth; never restate its size |
| Inter-crate dependency direction | `AGENTS.md` § *Dependency direction*; `scripts/check_dependency_direction.sh` |
| Fetch guard chain order | `AGENTS.md` § *Fetch guard chain*; `WreqDownloader::fetch_inner` |
| Bounded body read | `WreqDownloader::read_body_capped` + `DEFAULT_MAX_PAGE_BYTES` |
| TLS via `wreq`/BoringSSL, never `reqwest` | `AGENTS.md` § *Project rules*; `infrastructure/downloader/wreq_downloader.rs` |
| AI is remote-only; no local ONNX, no `ai` feature | `AGENTS.md` § *Semantic cleaning*; released in `v3.0.0` |
| AI egress: proxy is explicit per provider, the OS environment is never read | `.no_proxy()` in `infrastructure/ssrf.rs` and `domain/ssrf_guard.rs`; `--embedding-provider` |
| Boundedness lives in the capture sink | `AGENTS.md` § *Async rules*; issue `#1616` |
| No fsync per record — measured and accepted as a constraint | `VectorExporter::writer`; issue `#3000` |
| Dedup query default stays `drop` (ADR-0024) | `DedupQueryPolicy` in `domain/url_validation/dedup_policy.rs`; cost enumeration in [`0024`](0024-dedup-query-default-stays-drop.md) |
| Worktree identity, per-tree `.envrc`, no branch switching | `AGENTS.md` § *Worktree policy*; `scripts/githooks/identity-gate.sh` |

## Granite embedding profile dimensions

`domain/model_profile/builtins.rs` is the only definition of the numbers below in this tree, and
the citation it emits names that module by symbol. Recorded here because the implementation they
were read out of was deleted with the local inference stack, recoverable at tag
`onnx-tree/pre-step5` (commit `38ab6a31`): `AiModel::embedding_dim` returned 384 / 768 and
`AiModel::output_dim` returned 384.

| Profile | Native `dim` | Matryoshka |
| :--- | :--- | :--- |
| `granite-97m` | 384 | no |
| `granite-311m` | 768 (truncated to 384 in the vault) | yes |

Both: `context` = 32 768 tokens and `chars_per_token` =
`domain::options_spec::ai::DEFAULT_CHARS_PER_TOKEN`.

## Rules for a new ADR

1. **One page.** More than that is an issue or `docs/research/`.
2. **A number is never reused.** Take the next one after the highest ever used.
3. **Only two statuses may live here:** `Accepted`, or `Superseded by NNNN` on the old file plus
   `Supersedes` on the new one. A decision that is **not yet taken is an issue**, never a file
   here — an agent cannot tell a draft from law, and that is what poisoned the old corpus.
4. **The row in this file lands in the same commit** as the ADR. An ADR without a row cannot be
   cited.
5. **Cite by symbol or path, never by line number.** Line citations rot on every edit above them.
6. **Link the source of truth; never copy it.** A fact copied into prose is a fact that will rot.
