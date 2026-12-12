# Installation & Uninstall

WebFang is a **binaries-only** distribution. There is no `cargo install
webfang` and nothing is published to crates.io — the release automation sets
`git_only = true` and `publish = false` in `release-plz.toml`, so a
`cargo install webfang` cannot work. Get the binary from
[GitHub Releases](https://github.com/XaviCodeDev1000/webfang/releases/latest).

> [Releases](https://github.com/XaviCodeDev1000/webfang/releases) ·
> [Troubleshooting](troubleshooting.md) ·
> [CLI Reference](cli-reference.md) ·
> [Release Feature Matrix](release-feature-matrix.md)

---

## Quick path

1. Pick your platform in the [asset table](#1-pick-your-asset) and copy its
   download command.
2. [Verify the checksum](#2-verify-the-checksum) with the command for your
   shell.
3. Put the binary on your `PATH` using the per-platform steps
   ([Linux](#linux), [macOS](#macos-apple-silicon), [Windows](#windows)).
4. Confirm it runs: `webfang --version`.

If step 4 fails, go straight to
[install-time failures](troubleshooting.md#the-downloaded-binary-wont-run).

---

## 1. Pick your asset

Every release publishes **twelve archives — three per platform** — plus one
checksum file. The asset name carries the **full Rust target triple** — there
is no friendly OS alias and **no version in the name** (the version is in the
tag/URL, not the file). Each archive contains a **bare binary**: no install
script, no LICENSE, no README inside.

| Platform | CLI asset (inside the release) | Format |
| :--- | :--- | :--- |
| Linux x86_64 | `webfang-x86_64-unknown-linux-gnu.tar.gz` | `.tar.gz` |
| Linux ARM64 | `webfang-aarch64-unknown-linux-gnu.tar.gz` | `.tar.gz` |
| macOS Apple Silicon | `webfang-aarch64-apple-darwin.tar.gz` | `.tar.gz` |
| Windows x86_64 | `webfang-x86_64-pc-windows-msvc.zip` | `.zip` |
| Any platform | `SHA256SUMS.txt` | checksum manifest |

The other two archives per platform hold the MCP servers — same targets, same
format as the CLI archive for that platform:

| Platform | HTTP server | stdio server |
| :--- | :--- | :--- |
| Linux x86_64 | `webfang-mcp-x86_64-unknown-linux-gnu.tar.gz` | `webfang-mcp-stdio-x86_64-unknown-linux-gnu.tar.gz` |
| Linux ARM64 | `webfang-mcp-aarch64-unknown-linux-gnu.tar.gz` | `webfang-mcp-stdio-aarch64-unknown-linux-gnu.tar.gz` |
| macOS Apple Silicon | `webfang-mcp-aarch64-apple-darwin.tar.gz` | `webfang-mcp-stdio-aarch64-apple-darwin.tar.gz` |
| Windows x86_64 | `webfang-mcp-x86_64-pc-windows-msvc.zip` | `webfang-mcp-stdio-x86_64-pc-windows-msvc.zip` |

The CLI archive never contains an MCP binary: `webfang-mcp` and
`webfang-mcp-stdio` each have their own archive, because every archive holds
exactly one binary.

**There is no Intel macOS artifact.** `x86_64-apple-darwin` is deliberately
not built. The original reason was ONNX-local (no x64 macOS prebuilt for
ONNX Runtime); the ONNX removal makes that reason moot, but
the target list was never extended — each release re-trains on the artifact
list as-is, so the entry stays. If you are on an Intel Mac, there is nothing
to mis-download — see [Intel macOS](#intel-macos-unsupported).

Set the version once and reuse it. Copy the tag from
[the latest release](https://github.com/XaviCodeDev1000/webfang/releases/latest):

```bash
{{#include ../samples/installation/01-set-release-version.sh}}
```

<details>
<summary>Verify these names yourself (any release, any version)</summary>

```bash
{{#include ../samples/installation/02-list-release-assets.sh}}
```

Observed output for `v2.11.0`: <!-- version-stale:allow -->

(The trailing `version-stale:allow` marker tells `scripts/check_docs_version_pins.sh` that the version on that line records a past release instead of a pin a reader should copy.)

```text
SHA256SUMS.txt
SHA256SUMS.txt.sigstore.json
THIRD_PARTY_NOTICES.txt
THIRD_PARTY_NOTICES.txt.sigstore.json
webfang-aarch64-apple-darwin.tar.gz
webfang-aarch64-apple-darwin.tar.gz.sigstore.json
webfang-aarch64-unknown-linux-gnu.tar.gz
webfang-aarch64-unknown-linux-gnu.tar.gz.sigstore.json
webfang.spdx.json
webfang.spdx.json.sigstore.json
webfang-x86_64-pc-windows-msvc.zip
webfang-x86_64-pc-windows-msvc.zip.sigstore.json
webfang-x86_64-unknown-linux-gnu.tar.gz
webfang-x86_64-unknown-linux-gnu.tar.gz.sigstore.json
```

</details>

---

## 2. Verify the checksum

Each release ships a `SHA256SUMS.txt` listing the SHA-256 of every archive.
Verify **the archive you downloaded, before extracting it**. The command
differs per platform: `sha256sum` is GNU coreutils and does **not** exist on
stock macOS, and PowerShell has neither it nor `shasum`.

**Linux (GNU coreutils)** — checks the archive against the manifest:

```bash
{{#include ../samples/installation/03-verify-checksum-linux.sh}}
```

**macOS (`shasum`, ships with the system)** — BSD coreutils has no
`-c`/`--ignore-missing`; check the one file you downloaded:

```bash
{{#include ../samples/installation/04-verify-checksum-macos.sh}}
```

The two hashes must be identical.

**Windows (PowerShell)** — `Get-FileHash`, compared against the manifest line:

```powershell
(Get-FileHash webfang-x86_64-pc-windows-msvc.zip -Algorithm SHA256).Hash.ToLower()
Select-String -Path SHA256SUMS.txt -Pattern 'pc-windows-msvc'
```

If you have [GitHub CLI](https://cli.github.com) installed, it fetches both
files for you (it does **not** verify them — do step 2 anyway):

```bash
{{#include ../samples/installation/05-download-release-files.sh}}
```

> Every published asset carries a **real SLSA provenance attestation**, minted
> keyless by the release workflow, plus a `.sigstore.json` bundle next to it in
> the release. Verify a downloaded file against the digest you actually have:
>
> ```bash
> gh attestation verify webfang-x86_64-unknown-linux-gnu.tar.gz \
>   --repo XaviCodeDev1000/webfang
> ```
>
> `SHA256SUMS.txt` is the offline check and stays authoritative for integrity.
> The provenance table in the release body is WebFang's own L1 gate — a summary
> written by the workflow, not the attestation itself; verify against the API
> or the `.sigstore.json` bundle, never against that table.

---

## 3. Install

Every recipe below is copy-pasteable as a unit. The three unix steps —
**download, verify, extract** — are identical apart from the asset name, so
only the differing part is repeated per platform.

### Linux

```bash
{{#include ../samples/installation/06-install-linux.sh}}
```

Notes:

- The archive holds a **bare binary** and preserves its executable bit, so
  `tar xzf` alone is usually enough. Use `install -m 0755` (as above) to
  guarantee the bit regardless of how the archive was extracted — a
  file-manager double-click can drop it.
- The binary is `strip`ped, but it is **not** fully static: it links
  `libc`/`libm` (glibc), plus **`libstdc++` and `libgcc_s`** (BoringSSL is
  C++). All are standard on glibc distros, but a minimal or musl-based image
  will fail to load it until they are present. There is no `.deb`/`.rpm` and
  no bundled runtime to install.

### macOS (Apple Silicon)

```bash
{{#include ../samples/installation/07-install-macos.sh}}
```

> **Gatekeeper.** A binary downloaded with `curl`/`Safari` and then extracted
> carries the `com.apple.quarantine` extended attribute, and macOS kills it on
> first run with *"cannot be opened because the developer cannot be
> verified"*. It is not corrupt and the checksum will match. Remove the
> attribute with `xattr -d com.apple.quarantine webfang` (or
> `xattr -dr com.apple.quarantine <dir>`), then run it. Right-click → Open
> works too, once.

#### Intel macOS (unsupported)

**No artifact exists for Intel macOS, and that is deliberate** — it is a
decision, not a release gap, so do not go looking for an Intel macOS archive among the assets.

Building from source works on the normal developer path (Rust 1.100 toolchain,
cmake for BoringSSL — see [from source](#from-source-developers)). The old
ONNX excuse no longer applies (that removal dropped the `ai` feature and
the local engine), so a source build has **no semantic holes**: `--clean-ai`
resolves its endpoint through `--embedding-provider`, Obsidian vault search
included. What you lose on one machine is only runtime network policy —
**except** under `--offline`, where NO embeddings provider is usable: the
guard rejects every one of them, a remote endpoint or a loopback one, and
the run exits with 78. Since 3.0.0 there is no local engine to fall back
to, so `--clean-ai` and `--offline` are mutually exclusive. And `--offline`
gates the SEMANTIC-CLEANING providers, not the crawler's network: it means
"no semantic cleaning", not "no network" — it only works offline when no
embeddings provider is selected at all (no `--embedding-provider`, and no
provider with the `embedding` capability in the config), otherwise the run
fails with exit 78 (corrected 2026-10-21).

### Behind a corporate proxy?

WebFang ignores the proxy environment (`HTTP_PROXY`/`HTTPS_PROXY`/`ALL_PROXY`)
by design — for the AI endpoints and for crawling alike (#2500, see
[data flow](data-flow.md#proxy-posture-the-proxy-environment-is-ignored-by-design)).
If your network only egresses through a proxy, declare it explicitly in
`config.toml`: add a `[[proxies]]` entry (`id`, `url`, optional `allow_loopback`
and `network_policy`, and `auth` for Basic credentials) and reference it from
the provider with `proxy = "<id>"`, or use the inline table form. Only
`http`/`https` forward proxies are supported; credentials belong in
`proxy.auth`, never in the URL. There is no CLI `--proxy` flag and no env read.
Alternatively, run a local forwarding sidecar, point the provider's `base_url`
at it, and opt that provider into loopback endpoints; the sidecar talks to the
corporate proxy, WebFang does not. `webfang doctor` and `webfang show` print the
effective proxy origin, provenance, policy and auth-source label — never the
credential — on every run.

### Windows

```powershell
# 1. Download (PowerShell 5.1+)
$Version = "v12.2.0"
$Asset   = "webfang-x86_64-pc-windows-msvc.zip"
Invoke-WebRequest "https://github.com/XaviCodeDev1000/webfang/releases/download/$Version/$Asset" -OutFile $Asset
Invoke-WebRequest "https://github.com/XaviCodeDev1000/webfang/releases/download/$Version/SHA256SUMS.txt" -OutFile SHA256SUMS.txt

# 2. Verify BEFORE extracting
(Get-FileHash $Asset -Algorithm SHA256).Hash.ToLower()
Select-String -Path SHA256SUMS.txt -Pattern 'pc-windows-msvc'

# 3. Extract; the archive holds a single file named `webfang.exe`
Expand-Archive -Path $Asset -DestinationPath .

# 4. Put it on PATH (per-user, no admin)
$Bin = "$env:USERPROFILE\bin"
New-Item -ItemType Directory -Force -Path $Bin | Out-Null
Move-Item -Force webfang.exe "$Bin\webfang.exe"
[Environment]::SetEnvironmentVariable(
    "Path",
    [Environment]::GetEnvironmentVariable("Path", "User") + ";$Bin",
    "User")

# 5. Open a NEW terminal, then confirm
webfang --version
```

Notes:

- The binary is `webfang.exe` on Windows, `webfang` everywhere else. The
  command is `webfang` either way.
- `%USERPROFILE%\bin` avoids needing Administrator rights. The PATH edit only
  reaches **new** terminals — re-open yours before step 5.
- If the system-wide `%ProgramFiles%\webfang` route is preferred, copy
  `webfang.exe` there instead.

> **Visual C++ runtime.** The Windows artifact is built with MSVC, which links
> the **dynamic** CRT by default. A machine without the Visual C++
> Redistributable fails at startup with *"The code execution cannot proceed
> because `VCRUNTIME140.dll` was not found"*. That is the redistributable
> being absent, not a broken download — install the **Microsoft Visual C++
> Redistributable 2015-2022 (x64)** from Microsoft and re-run. Verify your
> checksum first either way, so the two causes stay distinguishable.

### MCP servers (from the release artifact)

Two of the three archives per platform hold an MCP server. Both expose the
same **36 tools**; what differs is how a client reaches them.

| Binary | Transport | Use it when |
| :--- | :--- | :--- |
| `webfang-mcp` | Streamable HTTP, `127.0.0.1:8080/mcp` by default | a local service that several clients share over HTTP |
| `webfang-mcp-stdio` | stdin/stdout (JSON-RPC) | a desktop client — Claude Desktop, OpenCode, Cline — spawns the server as a subprocess |

Installing them is the CLI's recipe unchanged: same `SHA256SUMS.txt`
verification, same extraction, same `PATH`. Only the asset name changes.

**stdio.** There is nothing to start by hand — the client owns the process.
Point its `command` at the installed binary; an **absolute path** is safest,
because a desktop client usually does not inherit your shell's `PATH`:

```bash
webfang-mcp-stdio
```

**HTTP.** Run it as a local service:

```bash
webfang-mcp --allow-anonymous                       # loopback only, no token
webfang-mcp --auth-token "$WEBFANG_MCP_AUTH_TOKEN"  # clients send Authorization: Bearer <token>
webfang-mcp --allow-anonymous --bind 127.0.0.1:9090  # move it off the default port
```

`webfang-mcp` **refuses to start without either `--allow-anonymous` or
`--auth-token`.** An unset credential used to mean "anyone who can reach the
socket", so the token-less default is a hard error, not a warning.
`--allow-anonymous` is a loopback affordance only: a routable bind still
requires `--auth-token`, and the transport is plain HTTP, so terminate TLS in
front of it before exposing it beyond localhost.

Both binaries accept `--export-roots <dir>` (repeatable or comma-separated).
Absolute `output_dir` / `checkpoint_dir` paths in a tool call are rejected
unless they fall under a declared root — relative paths always work, so you
only need this when a client passes absolute ones.

#### Sessions and the cookie jar

Both MCP binaries read `WEBFANG_COOKIE_JAR_SCOPE` once, at startup, when
their container is built — there is no server flag for it, and changing the
value needs a restart. The startup log states the effective scope and what a
request without a session id falls back to (`mcp_cookie_jar_scope_resolved`).
The exact spellings are the ones the [CLI Reference](cli-reference.md) renders
for the matching CLI flag; the behaviour each value buys is this table:

| Scope | Over HTTP (`webfang-mcp`) | Over stdio (`webfang-mcp-stdio`) |
| :--- | :--- | :--- |
| `shared` | Every session uses the one process jar; cookies set by one caller are visible to the next. | The one process jar — the same jar, reached without a session header. |
| `operation` | A fresh jar per tool call; nothing survives past the call it was made in. | A fresh jar per tool call, exactly as over HTTP. |
| `session` (default) | One jar per `Mcp-Session-Id`, released when that session ends. A request that carries no session id — the `initialize` call that creates the session, or a stateless transport — falls back to the process jar instead of a fresh one. | Never binds: stdio carries no `Mcp-Session-Id`, so `session` degenerates to the one process jar. |

**The stdio degeneration is the case to plan for.** Under the default
`session` scope, a long-lived stdio process (for example one spawned by an
editor that stays open all day) keeps a single jar that never resets while
the process lives, so cookies accumulate for the whole editor session. The
deterministic escape is `WEBFANG_COOKIE_JAR_SCOPE=operation`: it bounds the
jar to a single tool call regardless of transport, because it never depended
on a session header in the first place.

**A rejected value falls back to `session`, loudly.** An unrecognised scope
does not stop the server and does not approximate what you meant: it logs
`mcp_cookie_jar_scope_value_rejected` with the reason and the fallback, then
runs with the default. A typo in `shared` therefore gets you per-session
isolation over HTTP — the opposite of the process-wide jar you asked for —
so check the startup log if cookies behave more isolated than expected.
Values are matched case-insensitively.

**Migrating from the old process-wide default.** Before the `session`
default, every transport shared the one jar implicitly. To restore exactly
that behaviour under either binary, start the server with
`WEBFANG_COOKIE_JAR_SCOPE=shared`.

---

## Platform requirements

| Platform | Requirement | Why |
| :--- | :--- | :--- |
| Linux x86_64 / ARM64 | **glibc 2.39 or newer**; no musl build exists | The artifacts are built on GitHub's `ubuntu-latest` runner (Ubuntu 24.04, glibc 2.39) and link glibc directly. The floor is **inherited from the builder**, not a chosen target — so a distro older than Ubuntu 24.04 has no compatible artifact. |
| macOS | Apple Silicon only | Intel macOS has no artifact (decision pre-dating the ONNX removal; the target list was never extended). |
| Windows | Visual C++ Redistributable 2015-2022 (x64) | MSVC's default dynamic CRT. |
| Any | ~17 MB download, no installer, no bundled runtime | `strip`ped binary; needs only standard system libraries (glibc + libstdc++/libgcc_s). |

If a Linux binary dies immediately with
`/lib/x86_64-linux-gnu/libc.so.6: version 'GLIBC_2.xx' not found`, the distro
is older than the floor above. There is no musl/static artifact to fall back
to; build from source instead.

---

## What is *not* in the release binary

The release build is **one invocation** that compiles the CLI and both MCP
servers with **no capability features enabled**:

```bash
cargo build --release --locked --features "webfang_cli/mcp" \
  --target <target-triple> -p webfang_cli -p webfang_mcp --bins
```

The `mcp` feature of that command is inert (an explicit-empty marker): the
`webfang` CLI carries **zero MCP code** — the servers are the separate
`webfang-mcp` / `webfang-mcp-stdio` binaries in their own archives. (The
former `ai` feature no longer exists at all: remote-embedding
semantic cleaning ships in the default build —
[migration guide](ai-onnx-migration.md).)

The full capability-by-capability matrix — what each of the three binaries can
do, and the flags that bring each capability back when building from source —
lives in the [Release Feature Matrix](release-feature-matrix.md). The short
version, before you file a bug:

| Missing from the release binaries | Consequence |
| :--- | :--- |
| `chromium` feature | `--js-strategy full` is rejected at preflight (it needs a Chromium downloader). The default `static` strategy and the 3-layer `hybrid` strategy are unaffected. |
| `persistence` feature | The SQLite checkpoint store is absent. File-based `--resume` state is unaffected. |
| `console` feature | `tokio-console` is not available. Tracing via `--trace-file` is. |
| `adaptive-selectors` feature | Adaptive selector learning is off — its flags do not exist in this build. |

---

## From source (developers)

> Not an installation route for end users — this is the contributor path. It
> downloads and compiles every dependency, BoringSSL included.

**Prerequisites: Rust 1.100 (`rust-toolchain.toml` pins it), a C/C++ compiler,
`git`, and `cmake`.** `cmake` is mandatory: the HTTP client `wreq` → `btls`
→ `btls-sys` (formerly `boring2`/`boring-sys2`) compiles BoringSSL from C++ source on first build, and
without `cmake` the failure surfaces deep inside a build script with an error
that says nothing about the real cause.

```bash
{{#include ../samples/installation/08-build-from-source.sh}}
```

- `-p webfang_cli` builds only the CLI. Omitting it builds every workspace
  member.
- The first build compiles BoringSSL from source and takes minutes, not
  seconds. This is normal.
- **Build-time egress:** since the ONNX removal the only
  third-party endpoint a build touches is crates.io. (Pre-paso-6 builds also
  pulled ONNX Runtime from `cdn.pyke.io`.)

---

## Uninstall

WebFang never removes anything for you. Each binary is one file; the
**cache and output trees it creates are entirely your responsibility**.

### 1. Remove the binary

| Install location | Command |
| :--- | :--- |
| Linux, `/usr/local/bin` | `sudo rm /usr/local/bin/webfang` |
| Linux, `~/.local/bin` | `rm ~/.local/bin/webfang` |
| macOS, `/usr/local/bin` | `sudo rm /usr/local/bin/webfang` |
| Windows, `%USERPROFILE%\bin` | `Remove-Item "$env:USERPROFILE\bin\webfang.exe"` |

If you also installed the MCP servers, they are removed the same way: the same
directory, the same commands, with `webfang` replaced by `webfang-mcp` and
`webfang-mcp-stdio` (`.exe` on Windows). They share no state of their own —
the caches below are the only other thing a run leaves behind.

### 2. Remove the data

**Check where things actually live first.** The biggest artifacts live under
the webfang cache base; the expected output tree lives next to your runs.
(The historical ~372 MB ONNX model cache is a predates the removal: the
current binary never creates it — see the legacy note
[below](#the-model-cache-is-the-exception).) Start at the webfang cache base:

```bash
{{#include ../samples/installation/09-find-cache-base.sh}}
```

Every `webfang/…` row in the table below is **relative to that base** — the
table does not repeat the `webfang/` prefix on Windows, so
`%LOCALAPPDATA%\webfang\state` is the state directory, not
`%LOCALAPPDATA%\webfang\webfang\state`.

The config base is the sibling you will also want when cleaning up:
`~/.config` (Linux), `~/Library/Application Support` (macOS), `%APPDATA%`
(Windows).

> ⚠️ **The model cache was NOT under any of those bases** — legacy, pre-removal.
> It was the only entry in this table that did not live under the
> webfang cache base, and [§ below](#the-model-cache-is-the-exception) keeps
> its exact location on each platform for cleanup after an upgrade from an
> old release. `XDG_CACHE_HOME` moves the webfang roots; it never moved the
> model.
>
> Also note `XDG_CACHE_HOME` / `XDG_CONFIG_HOME` are honored **only when they
> hold an absolute path** — a relative or empty value is ignored, and the
> platform default is used instead. The `echo` above prints the variable even
> when WebFang ignores it; a path that looks wrong is probably this.

| Path (relative to the base above) | Created by | Size | Auto-cleaned? |
| :--- | :--- | :--- | :--- |
| `webfang/state/<domain>.json` | `--resume` | KBs, grows with processed-URL count | No — relocatable via `--state-dir` / `WEBFANG_STATE_DIR` |
| `webfang/state/<domain>.json.lock` | every `RecordStore` write | 0 B | **No — permanent by design.** See the note below. |
| `webfang/state/<domain>.json.bak` | migrating a stale state version | same as state | No — an existing backup is kept as-is |
| `~/.webfang/crawl.db` — **absolute**, under `$HOME`, not the cache base | crawl/scrape runs that persist to SQLite (only with the `persistence` feature — **absent from the release binary**): extraction fingerprints, resources, chunks, notes | grows with fingerprinted pages | Rows older than N days are pruned (plus `VACUUM`) when a run passes `--retention-days N`; otherwise delete the file while no run is active. Relocatable via `--db-path` / `WEBFANG_DB_PATH` |
| `huggingface/hub/` — legacy only, see [below](#the-model-cache-is-the-exception) | **pre-removal releases only** — current builds never write it | 0 for current builds; up to **372 MB** / ~1.2 GB for old ones | No — relocatable via **`HF_HOME`**, a HuggingFace variable, *not* `WEBFANG_*` |
| `<output_dir>/` — Markdown, `export.jsonl`, `rag_dataset/`, `_inbox/` | every run | unbounded — **your data** | Opt-in: files older than N days are pruned when a run passes `--retention-days N`. Relocatable via `-o` / `WEBFANG_OUTPUT`; defaults to `output/` in the current directory |
| `webfang/config.toml` (under the **config** base: `~/.config`, `~/Library/Application Support`, `%APPDATA%`) | you, by editing it | KBs | No — relocatable via `WEBFANG_CONFIG` or `XDG_CONFIG_HOME` |

> **The `.lock` sentinel is supposed to survive.** `<domain>.json.lock` is
> created on demand and *intentionally never unlinked*; the real mutual
> exclusion is an advisory `flock` the kernel releases when the process exits,
> including after a `kill -9`. Its presence after an uninstall is correct
> behaviour, **not** a failed removal. See
> [troubleshooting.md](troubleshooting.md#leftover-lock-files-in-the-state-directory--is-my-state-corrupted).

To remove the webfang-owned cache roots and leave everything else alone:

```bash
{{#include ../samples/installation/10-remove-cache-roots.sh}}
```

```powershell
# Windows: cache + state, but NOT the model cache
Remove-Item -Recurse -Force "$env:LOCALAPPDATA\webfang"
```

#### The model cache is the exception (legacy)

Since the ONNX removal the current binary never creates
this cache: there is no local model to fetch, and no hf-hub dependency
remains. **If you are upgrading from a pre-paso-6 release**, the directory a
previous binary filled still exists, is inert, and is entirely yours to
delete; the details:

`hf_hub` (used by pre-paso-6 releases) does not use WebFang's platform
helper. Its default is
`dirs::home_dir()/.cache/huggingface/hub` — literally `~/.cache/…` on
**every** platform, including macOS and Windows, where the webfang cache base
is `~/Library/Caches` and `%LOCALAPPDATA%` respectively. It is only moved by
`HF_HOME`, and no `WEBFANG_*` or `XDG_*` variable relocates it.

| Platform | Default model cache (no `HF_HOME`) | With `HF_HOME=/some/dir` |
| :--- | :--- | :--- |
| Linux | `~/.cache/huggingface/hub` | `/some/dir/hub` |
| macOS | `~/.cache/huggingface/hub` — **not** `~/Library/Caches/…` | `/some/dir/hub` |
| Windows | `%USERPROFILE%\.cache\huggingface\hub` — **not** `%LOCALAPPDATA%\…` | `/some/dir/hub` |

To confirm before deleting, and to remove it:

```bash
{{#include ../samples/installation/11-remove-model-cache.sh}}
```

```powershell
# Windows
$HF = if ($env:HF_HOME) { $env:HF_HOME } else { "$env:USERPROFILE\.cache\huggingface" }
$HF
Remove-Item -Recurse -Force $HF
```

If `HF_HOME` is set, the default location is empty and deleting it recovers
nothing — which is why the confirmation line comes first, and why the two are
never collapsed into one `rm`.

**Never** delete a `webfang` directory without reading the path you built
above — a relative or empty base would resolve to somewhere unintended, and
`<output_dir>` is user data with no backup.

---

## Checklist

A fresh install is done when all of these are true:

- [ ] I picked the asset whose target triple matches my machine
      (Apple Silicon, not "Intel").
- [ ] The SHA-256 of my archive matches its line in `SHA256SUMS.txt`.
- [ ] The binary is executable (`chmod +x` / `install -m 0755`) and on `PATH`.
- [ ] `webfang --version` prints a version.
- [ ] On macOS, `com.apple.quarantine` is cleared if the first run was killed.
- [ ] I know where my `output/` directory is, and that uninstalling will not
      remove it.

---

## Next step

- [Troubleshooting](troubleshooting.md) — install-time failures, slow crawls,
  WAF blocks, SSRF refusals.
- [CLI Reference](cli-reference.md) — the complete flag reference.
- [Debugging & Observability](debugging.md) — tracing, correlation IDs, and
  the `jq` query cookbook.
