# webfang

**Web scraper de alto rendimiento con arquitectura modular para datasets RAG, crawling inteligente y exportación multi-formato.**

[![CI](https://github.com/XaviCodeDev1000/webfang/actions/workflows/ci.yml/badge.svg)](https://github.com/XaviCodeDev1000/webfang/actions)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.100+-orange)](https://rust-lang.org)
<!-- The badges above are LIVE (shields.io reads the workflow) or static-but-checked
     facts (license, MSRV). Static COUNTS are deliberately absent: a hand-written test or
     Miri count drifts silently. scripts/check_docs_claims.sh fails on a new static
     metric badge and cross-checks the MSRV badge against Cargo.toml. -->

[Installation](#installation) · [Quick Start](#-quick-start) · [Uninstall](#uninstall) · [Architecture](#-architecture) · [Features](#-features) · [CLI Reference](#cli-reference) · [MCP Server](#mcp-server) · [Developer Guide](#developer-guide)

---

## Installation

WebFang is a **binaries-only** distribution. Nothing is published to crates.io,
so `cargo install webfang` cannot work. Every release publishes **twelve
archives — three per platform** — plus a checksum manifest, on
[GitHub Releases](https://github.com/XaviCodeDev1000/webfang/releases/latest):

| Platform | CLI asset | Format |
| :--- | :--- | :--- |
| Linux x86_64 | `webfang-x86_64-unknown-linux-gnu.tar.gz` | `.tar.gz` |
| Linux ARM64 | `webfang-aarch64-unknown-linux-gnu.tar.gz` | `.tar.gz` |
| macOS Apple Silicon | `webfang-aarch64-apple-darwin.tar.gz` | `.tar.gz` |
| Windows x86_64 | `webfang-x86_64-pc-windows-msvc.zip` | `.zip` |
| Any | `SHA256SUMS.txt` | checksums |

The MCP servers ship in the same release, one binary per archive, on the same
four platforms and in the format that platform's CLI archive uses:

| Platform | HTTP server | stdio server |
| :--- | :--- | :--- |
| Linux x86_64 | `webfang-mcp-x86_64-unknown-linux-gnu.tar.gz` | `webfang-mcp-stdio-x86_64-unknown-linux-gnu.tar.gz` |
| Linux ARM64 | `webfang-mcp-aarch64-unknown-linux-gnu.tar.gz` | `webfang-mcp-stdio-aarch64-unknown-linux-gnu.tar.gz` |
| macOS Apple Silicon | `webfang-mcp-aarch64-apple-darwin.tar.gz` | `webfang-mcp-stdio-aarch64-apple-darwin.tar.gz` |
| Windows x86_64 | `webfang-mcp-x86_64-pc-windows-msvc.zip` | `webfang-mcp-stdio-x86_64-pc-windows-msvc.zip` |

Download `webfang-<target>` for the CLI and `webfang-mcp-<target>` /
`webfang-mcp-stdio-<target>` for MCP: the CLI archive holds only the CLI
binary, never an MCP one. Install steps are identical — see
[MCP servers](docs/src/installation.md#mcp-servers-from-the-release-artifact).

**There is no Intel macOS artifact.** The release target list is unchanged
and deliberately does not include `x86_64-apple-darwin` (historically, ONNX
Runtime had no x64 macOS prebuilt; after the ONNX removal the reason is moot
but no target was added). Each archive holds a bare binary: verify the
checksum, then `chmod +x` and put it on your `PATH`.

<details>
<summary>Linux, end to end</summary>

```bash
VERSION=v12.1.0   # ← the tag from the releases page
curl -fLO "https://github.com/XaviCodeDev1000/webfang/releases/download/${VERSION}/webfang-x86_64-unknown-linux-gnu.tar.gz"
curl -fLO "https://github.com/XaviCodeDev1000/webfang/releases/download/${VERSION}/SHA256SUMS.txt"
sha256sum -c SHA256SUMS.txt --ignore-missing   # verify BEFORE extracting
tar xzf webfang-x86_64-unknown-linux-gnu.tar.gz
sudo install -m 0755 webfang /usr/local/bin/webfang
webfang --version
```

</details>

**Full verified commands for all four platforms, per-shell checksum commands
(`sha256sum` does not exist on stock macOS or in PowerShell), platform
requirements (glibc floor, no musl, Windows VC++ runtime, macOS Gatekeeper),
and every on-disk root an install leaves behind:
[docs/src/installation.md](docs/src/installation.md).**

<details>
<summary>Install from source (contributors, not an end-user route)</summary>

Requires Rust 1.100, a C/C++ compiler, and **`cmake`** — `wreq` → `btls` →
`btls-sys` (formerly `boring2`/`boring-sys2`) compiles BoringSSL from C++ on first build, and without
`cmake` the failure surfaces deep in a build script with an error that says
nothing about the real cause.

```bash
git clone https://github.com/XaviCodeDev1000/webfang.git
cd webfang
cmake --version
cargo build --release --locked --features mcp -p webfang_cli
./target/release/webfang --version
```

</details>

---

## Quick Start

```bash
# Scrape a single page (after the Installation step above)
webfang --url https://example.com

# Crawl an entire site
webfang --url https://example.com --use-sitemap --max-pages 50

# Export for RAG pipelines (semantic cleaning via a remote embedding endpoint)
webfang --url https://example.com --export-format jsonl \
  --clean-ai --embedding-provider ollama
```

Output is saved to `output/` as Markdown by default.

---

## Architecture

Clean Architecture with enforced dependency direction across 5 workspace crates
(3 de producción + `webfang_test_utils` y `webfang_benchmark`, de soporte):

```
webfang_cli ──→ webfang_core
webfang_mcp ──→ webfang_core
```

| Crate | Purpose | Key Dependencies |
|-------|---------|-----------------|
| `webfang_core` | Domain, application, infrastructure (incl. semantic cleaning via remote `EmbeddingPort` adapters) | wreq, tokio, scraper, lol_html |
| `webfang_mcp` | MCP server for AI agents | rmcp |
| `webfang_cli` | Binary entry point + CLI parsing | clap |

**Dependency direction:** `cli → core` and `mcp → core`. `cli` does **not** depend on
`mcp` — the two are siblings over `core`. Enforced by
`scripts/check_dependency_direction.sh` in the `repo-guards` job. The former `webfang_ai` crate (local ONNX) was removed in ADR-0004 paso 6 — see [docs/src/ai-onnx-migration.md](docs/src/ai-onnx-migration.md).

---

## Features

| Feature | Description |
|---------|-------------|
| **Content extraction** | Readability-based extraction — strips menus, ads, sidebars |
| **Semantic cleaning** | `--clean-ai` filters irrelevant content with remote embeddings (`--embedding-provider`) — BYO endpoint |
| **Multi-format export** | Markdown, JSON, JSONL (RAG), Vector (embeddings) |
| **Obsidian integration** | Direct vault saves with wiki-links and metadata |
| **Sitemap discovery** | Auto-discovers all pages via robots.txt + sitemap.xml |
| **Asset download** | Images and documents (PDF, DOCX, XLSX) |
| **WAF detection** | Detects Cloudflare, reCAPTCHA, hCaptcha, DataDome |
| **MCP server** | 36 tools for AI agent integration |
| **Rate limiting** | Configurable with Retry-After respect |
| **Resume** | Continues interrupted crawls with `--resume` |
| **TLS fingerprinting** | wreq impersonates real browsers to bypass WAFs |

---

## CLI Reference

### Basic usage

```bash
# Single page
webfang --url https://example.com

# With selector (CSS)
webfang --url https://example.com --selector "article h1"

# Multi-page crawl
webfang --url https://example.com --max-pages 50 --concurrency 4

# Sitemap-based crawl
webfang --url https://example.com --use-sitemap --sitemap-url https://example.com/sitemap.xml
```

### Selecting content with `--selector`

`--selector` **replaces** the extraction strategy instead of narrowing it: the
matched elements are the content. Nothing is trimmed, re-ranked or re-ordered
afterwards.

```bash
webfang --url https://example.com/post --selector "article"
```

What differs from a run without a selector:

| | no selector | with `--selector` |
|---|---|---|
| `content` / `html` | Readability's cleaned article | the matched elements, verbatim |
| links | resolved by Readability | resolved against the page URL |
| `title` | Readability's title | `<title>` of the full document |
| `author` | byline, then document metadata | document metadata only |
| `date` | document metadata, then Readability's `published_time` as a fallback | document metadata (the same cascade; no Readability fallback) |
| `excerpt` | first paragraph or meta description | empty |
| minimum-content guard | fails when the extraction is under 50 characters | **not applied** — a short heading is a legitimate answer to `--selector h3` |

Two details worth knowing:

- **Row and cell selectors** (`tr`, `td`, `th`, `thead`, `tbody`, `tfoot`) get a
  synthetic `<table><tbody>` around the fragment. A bare `<tr>` is not valid
  standalone HTML and loses its tags when converted, so this is the only case
  where the `html` field is not literally what the selector matched.
- **The date** is the source string, trimmed — the same shape legible returns, so
  the frontmatter never carries two date styles depending on the route. Both routes
  read the **raw** document: `clean_html` strips the head, so Readability never sees
  the JSON-LD blocks or the `<meta>` tags the date lives in. A page that declares no
  date gets **no** `date:` line rather than today's date.
- **Tables without a `<th>`** degrade to one paragraph per cell instead of a
  Markdown table. Tables with a header row — with or without `<thead>` —
  convert correctly. Tracked in #2540.

### Output formats

```bash
webfang --url https://example.com --format markdown    # Default
webfang --url https://example.com --format json
webfang --url https://example.com --export-format jsonl
webfang --url https://example.com --export-format vector
```

### Debugging & tracing

Every run can emit a JSONL trace (no external collector needed). Each
operation shares a `trace_id`; each page gets its own `span_id`.

```bash
# Emit a trace + verbose logs
webfang --url https://example.com --trace-file debug.jsonl -vvv

# Reconstruct one operation, list errors, find the slowest spans
# (analyze_trace is a workspace tooling binary, not part of the release archive)
cargo run -q -p webfang_benchmark --bin analyze_trace -- debug.jsonl trace <trace_id>
cargo run -q -p webfang_benchmark --bin analyze_trace -- debug.jsonl errors
cargo run -q -p webfang_benchmark --bin analyze_trace -- debug.jsonl slow 20
```

See [docs/src/debugging.md](docs/src/debugging.md) for the full query cookbook and
[docs/src/troubleshooting.md](docs/src/troubleshooting.md) for common problems.

### AI cleaning

```bash
webfang --url https://example.com --clean-ai --export-format jsonl
```

> **ONNX local ya no existe (ADR-0004 paso 6).** `--clean-ai` resuelve su endpoint con
> `--embedding-provider` (env `WEBFANG_EMBEDDING_PROVIDER`): necesitás un endpoint propio
> (BYO-key, el coste es tuyo), y el zero-config offline-total con inferencia se perdió.
> Los shims `--ai-model`, `--max-tokens`, `AI_MODEL_ID`, `WEBFANG_AI_MODEL_ID`, `WEBFANG_AI_ENGINE`
> y `WEBFANG_MAX_TOKENS` se retiraron: los flags ya no parsean (error estándar de clap, exit 64) y
> las env se ignoran en silencio. Los vaults con vectores de
> Granite conviene re-indexarlos. En `--offline` no hay provider de embeddings que sirva: el guard
> rechaza cualquier endpoint (también uno en `127.0.0.1`) y sale con exit 78. El "loopback" del
> aviso del paso 5 era el modelo local ONNX, que este paso eliminó. Detalle paso a paso en
> [docs/src/ai-onnx-migration.md](docs/src/ai-onnx-migration.md).

### Obsidian

```bash
webfang --url https://example.com --obsidian-wiki-links --quick-save
```

### Control

```bash
webfang --url https://example.com --max-pages 100 --delay-ms 1000 --timeout-secs 30
webfang --url https://example.com --download-images --download-documents
webfang --url https://example.com --dry-run
webfang --url https://example.com --quiet
```

### DOM Pre-pruning

Before passing HTML to Readability, invisible elements are automatically removed:

```bash
# Pre-pruning is ENABLED by default
webfang --url https://example.com

# Explicitly enable (same as default)
webfang --url https://example.com --dom-preprune

# Disable pre-pruning
webfang --url https://example.com --dom-preprune=false

# Via environment variable
WEBFANG_DOM_PREPRUNE=false webfang --url https://example.com
```

Pre-pruning removes:
- Elements with `display: none` or `visibility: hidden`
- Empty wrapper elements (div, span, p, section, article) without attributes

### Retry & backoff

```bash
webfang --url https://example.com --max-retries 5 --backoff-base-ms 2000 --backoff-max-ms 30000
```

### Resume interrupted crawls

```bash
webfang --url https://example.com --resume
webfang --url https://example.com --resume --state-dir /tmp/webfang-state
```

### Batch mode

```bash
# Read URLs from stdin (one per line)
webfang --batch < urls.txt

# Read URLs from a file
webfang --batch-file urls.txt --batch-concurrency 10
```

### Elastic ingestion pipeline

```bash
webfang --url https://example.com --elastic --ram-budget 4GB --cpu-cores 4
webfang --url https://example.com --elastic --db-path ./webfang.db
webfang --url https://example.com --output-vectors vectors.jsonl
```

### TLS/HTTP2 profile

```bash
webfang --url https://example.com --h2-profile Chrome145
```

### Full reference

```bash
webfang --help
```

---

## MCP Server

The MCP server provides **36 tools** across **9 categories** for AI agent integration.

> **Note:** the `webfang` CLI does **not** expose a `--mcp` flag (running `webfang --mcp` fails with `error: unexpected argument '--mcp' found`). The MCP servers are separate binaries, shipped as their own archives in every release: `webfang-mcp` (HTTP) and `webfang-mcp-stdio` (stdio). See [MCP servers (from the release artifact)](docs/src/installation.md#mcp-servers-from-the-release-artifact).

From a source build:

```bash
# HTTP mode (Streamable HTTP at http://127.0.0.1:8080/mcp)
cargo run -p webfang_mcp --bin webfang-mcp --features persistence

# stdio mode (for OpenCode, Claude Desktop, Cursor; JSON-RPC over stdin/stdout)
cargo run -p webfang_mcp --bin webfang-mcp-stdio --features persistence
```

| Category | Tools |
|----------|-------|
| Scraping (8) | `scrape_url`, `scrape_with_options`, `scrape_batch`, `crawl_site`, `crawl_with_sitemap`, `discover_urls`, `discover_sitemap`, `detect_spa` |
| Content (7) | `clean_html`, `convert_html_to_markdown`, `extract_links`, `highlight_code_blocks`, `convert_wiki_links`, `generate_frontmatter`, `generate_rich_metadata` |
| Export (4) | `export_file`, `export_jsonl`, `export_vector`, `process_export_pipeline` |
| URL Utils (6) | `validate_url`, `extract_domain`, `normalize_url`, `match_url_pattern`, `is_internal_link`, `url_to_file_path` |
| Security (4) | `detect_waf`, `verify_waf_integrity`, `list_waf_providers`, `get_scrape_metrics` |
| Obsidian (3) | `detect_obsidian_vault`, `build_obsidian_uri`, `open_in_obsidian` |
| AI (2) | `semantic_cleaner`, `search_obsidian` |
| Axtree (1) | `get_accessibility_snapshot` |
| Assets (1) | `download_assets` |

---

## Configuration

Config file: `~/.config/webfang/config.toml`

```toml
format = "markdown"
max_pages = 50
delay_ms = 500
use_sitemap = true
```

CLI arguments override config file values.

---

## Build Features

Features are compiled in at **build** time. A release binary is built with
`--features mcp`, so only `default` and `mcp` are present in it — everything
else needs a [source build](#installation). The `ai` feature is gone (ADR-0004
paso 6): semantic cleaning is runtime-configured remote embeddings, not a
build feature.

| Feature | Activates | In the release binary? |
|---------|-----------|--------|
| `default` (an **empty set** since #1813 T4) | Nothing — the old `images` + `documents` markers were emptied because they selected no capability | ✅ Yes, but it enables nothing |
| `mcp` | The `webfang_mcp` crate's MCP server | ⚠️ The CLI's `mcp` feature gates no shipped code. The servers ship as separate binaries in their own archives (`webfang-mcp`, `webfang-mcp-stdio`). See [MCP Server](#mcp-server) |
| `persistence` | SQLite checkpoint store | ❌ No — `--features persistence` from source |
| `chromium` | Headless Chrome for `--js-strategy full` (rejected at preflight without it) | ❌ No — `--features chromium` from source |
| `adaptive-selectors` | Adaptive selector learning | ❌ No — from source |
| `console` | Tokio console (debugging) | ❌ No — `--features console` from source |

---

## Uninstall

WebFang removes nothing for you. The binary is one file; everything else it
touched is yours to delete.

```bash
# 1. The binary
sudo rm /usr/local/bin/webfang            # or ~/.local/bin/webfang

# 2. Cache + state + user-agent cache
rm -rf "${XDG_CACHE_HOME:-$HOME/.cache}/webfang"

# 3. Your own output — NOT deleted by webfang, and not backed up
ls output/
```

> WebFang no longer uses a local model cache: ONNX local was removed
> (ADR-0004 paso 6) and the binary never touches `~/.cache/huggingface`.
> Releases before the ONNX retirement cached models under
> `${HF_HOME:-$HOME/.cache/huggingface}` (HuggingFace's own `HF_HOME`, not any
> `WEBFANG_*` variable); if you upgraded from one, that directory is inert and
> yours to delete.
```

The commands above are POSIX-shell commands. On macOS the webfang cache base
is `~/Library/Caches`. The PowerShell equivalents are in the guide.

`webfang/state/<domain>.json.lock` is a **permanent sentinel**; its survival
after an uninstall is correct behaviour, not a failed removal.

> Windows/macOS paths, the full table of what each run creates, and the
> per-platform commands:
> [docs/src/installation.md#uninstall](docs/src/installation.md#uninstall).

---

## Testing

```bash
# Run all tests
cargo nextest run --workspace

# Run with coverage
cargo llvm-cov --all-features

# Run Miri (memory safety verification)
cargo +nightly miri test --lib
```

**Test suite:** the count is deliberately not written here — a hand-copied number drifts
silently. Run `cargo nextest run --workspace` and read the `Summary` line; that output is
the only accepted figure.

**Miri status:** the Miri lanes are **advisory**: scheduled-only (Monday 00:00 UTC),
`continue-on-error`, and never a merge gate (`ci.yml` #1510). There is no "passing" badge
because a static badge cannot express a per-run result. The four lanes are
`domain`, `core`, `infra-fast` and `infra-slow`; read the conclusion of the last scheduled
run, not this document:

```bash
gh run list --workflow=ci.yml --event schedule --limit 1 --json databaseId -q '.[0].databaseId' \
  | xargs -I{} gh api "repos/XaviCodeDev1000/webfang/actions/runs/{}/jobs?per_page=100" \
      --jq '.jobs[] | select(.name|test("Miri")) | [.name,.conclusion] | @tsv'
```

**Known Miri limitation (why a lane can be red on a healthy tree):** `servo_arc` (via
`lol_html::rewrite_str`) trips Tree Borrows, whose rules are still experimental, and
BoringSSL FFI / inline asm / recent syscalls cannot be interpreted at all. Those sites are
gated per test with `#[cfg_attr(miri, ignore = "<reason>")]` — the reason names the
mechanism, never a bare "unsupported".

**Concurrency verification (DoD #507):** Miri valida las unidades lock-free puras (AtomicUsize counters, mpsc channel); la concurrencia de alto nivel se cubre con tests de integración que ejercitan CancellationToken/shutdown y backpressure (abort de stragglers, canales acotados).

---

## Developer Guide

### Workspace structure

```
webfang/
├── crates/
│   ├── webfang_core/     # Domain + application + infrastructure
│   ├── webfang_mcp/      # MCP server
│   └── webfang_cli/      # Binary entry point
├── Cargo.toml                 # Workspace manifest
└── .github/workflows/ci.yml  # CI pipeline
```

### Development commands

```bash
# Quick verification (check + clippy + fmt) — matches the CI gate
cargo check --workspace && cargo clippy --workspace --all-targets --all-features -- -D warnings -W clippy::cognitive_complexity -W clippy::too_many_lines && cargo fmt --all -- --check

# Run tests
cargo nextest run --workspace

# Build release
cargo build --release -p webfang_cli
```

### Architecture rules

- **Dependency direction:** `cli → core` and `mcp → core`, never reverse. `cli` does not
  depend on `mcp`; both are siblings over `core`.
- **Port/Adapter pattern:** Domain defines traits, Infrastructure implements them
- **Error types:** see the error stratification in [AGENTS.md](AGENTS.md)
- **User-facing errors and internal logs:** English.

**Stack:** Rust 1.100 · Tokio · wreq (TLS fingerprint) · scraper 0.27 · lol_html

---

## Documentation

| Resource | Covers |
|----------|--------|
| [AGENTS.md](AGENTS.md) | AI agent instructions, code intelligence integration |
| [docs/src/installation.md](docs/src/installation.md) | Verified install + uninstall for the binaries-only release: asset names, per-shell checksums, platform floors |
| [docs/src/debugging.md](docs/src/debugging.md) | Tracing, correlation IDs, query cookbook (`analyze_trace` binary + `jq` samples) |
| [docs/src/troubleshooting.md](docs/src/troubleshooting.md) | Common failures: slow crawls, silent errors, WAF blocks, local/internal targets refused by the SSRF guard |
| [docs/ssrf-layers.md](docs/ssrf-layers.md) | Which SSRF layer blocks what, and which `WEBFANG_*` variable lifts which layer |
| [docs/src/overview.md](docs/src/overview.md) | Architecture, crate map and what each piece is for |
| [docs/src/cli-reference.md](docs/src/cli-reference.md) | Generated reference of every flag, subcommand and exit code |
| `webfang --help` | Full CLI reference |

---

## Contributing

1. Fork → branch `feature/name` → commit → PR
2. Tests must pass: `cargo nextest run --workspace`
3. Conventional Commits: `feat:`, `fix:`, `refactor:`, `ci:`, `docs:`
4. Read [AGENTS.md](AGENTS.md) for architecture rules and tooling

---

## License

MIT OR Apache-2.0
