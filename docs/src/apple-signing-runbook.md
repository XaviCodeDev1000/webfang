# Apple Signing & Notarization Runbook

This page is a **plan, not a description of shipped behaviour**. Nothing in the
release pipeline signs or notarizes a macOS binary today. What follows records
exactly what exists (measured), what is missing, the steps that would activate
signing, how to verify each intermediate state, and how to get back to today's
artifacts.

Scope: the `aarch64-apple-darwin` leg of `.github/workflows/release.yml`. The
other three legs are unaffected by everything on this page.

## How to read the evidence in this page

- **Measured** — the claim carries the command that produced it, or a
  `path:line` anchor. Every measurement was taken at commit `2565f712`, the
  same commit the recorded release was built from. Line numbers rot on every
  edit above them: the **step name** next to the number is the stable anchor,
  the number only says where the step was when this page was written.
- **NO MEDIDO** — the fact was *not* measured. Each one is numbered and listed
  in [Not measured](#not-measured) with the fact that is missing. An item on
  that list is a task, not a footnote.
- This page prices nothing, invents no secret, and states no Apple requirement
  that is not quoted verbatim from Apple's own pages (quotes and fetch date in
  [The Apple documentation this plan rests on](#41-the-apple-documentation-this-plan-rests-on)).

---

## 1. What exists today

### 1.1 The macOS leg is one matrix entry of one build job

| Property | Value | Anchor |
| :--- | :--- | :--- |
| job | `build`, `name: Build ${{ matrix.target }}` | `.github/workflows/release.yml:204-206` |
| runner | `runs-on: ${{ matrix.os }}`, matrix entry `os: macos-latest` | `.github/workflows/release.yml:210`, `:226` |
| target | `aarch64-apple-darwin` | `.github/workflows/release.yml:225` |
| archive | `tar.gz` | `.github/workflows/release.yml:227` |
| timeout | 90 minutes | `.github/workflows/release.yml:207` |
| job permissions | `contents: read` — the only permission the job requests | `.github/workflows/release.yml:208-209` |

There is no Intel macOS entry: the matrix says so in its own comment
(`.github/workflows/release.yml:222-224`).

The steps of that job, in order, with the step names quoted verbatim:

| # | Step | Anchor | On the macOS leg |
| :--- | :--- | :--- | :--- |
| 1 | `actions/checkout` (the validated commit) | `.github/workflows/release.yml:235` | runs |
| 2 | `dtolnay/rust-toolchain` | `.github/workflows/release.yml:241` | runs |
| 3 | `Swatinem/rust-cache` | `.github/workflows/release.yml:253` | runs |
| 4 | `Install cross-compilation tools` | `.github/workflows/release.yml:261` | **skipped** — `if: matrix.cross` (`.github/workflows/release.yml:262`) |
| 5 | `Build release binary` | `.github/workflows/release.yml:283` | runs |
| 6 | `Strip binaries (Linux/macOS)` | `.github/workflows/release.yml:310` | runs — `if: runner.os != 'Windows'` (`.github/workflows/release.yml:311`) |
| 7 | `Derive SOURCE_DATE_EPOCH` | `.github/workflows/release.yml:324` | runs |
| 8 | `Locate GNU tar` | `.github/workflows/release.yml:344` | runs — same `runner.os` guard (`.github/workflows/release.yml:345`) |
| 9 | `Compress (Unix, normalized)` | `.github/workflows/release.yml:377` | runs — same guard (`.github/workflows/release.yml:378`) |
| 10 | `Compress (Windows, deterministic)` | `.github/workflows/release.yml:420` | **skipped** (its `if:` excludes non-Windows) |
| 11 | `Assert archive reproducibility invariants` | `.github/workflows/release.yml:444` | runs |
| 12 | `Upload artifact` | `.github/workflows/release.yml:477` | runs |

Twelve steps in 1133 lines of workflow (`wc -l .github/workflows/release.yml`).
Not one of them touches a certificate, a keychain, a code signature or Apple's
notary service.

### 1.2 No Apple signing of any kind exists, and no repository secret is read

Two measurements, both offline and both re-runnable from a checkout:

```bash
grep -nEi 'codesign|notari|keychain|stapler|Developer ID|productsign|pkgbuild' .github/workflows/release.yml
# prints no line, exit status 1: zero matches

grep -cE 'secr[e]ts' .github/workflows/release.yml
# 0 — the release workflow reads no repository secret at all
```

The only secret name that appears anywhere in that file sits in a comment, and
the comment says it is not wired up: `RULESET_READER_TOKEN`, "optional, no
secret wiring added here" (`.github/workflows/release.yml:120-121`).

There **is** a signature on every published asset, and it is not an Apple one:
the `sign` job (`name: Sign every published asset (keyless)`,
`.github/workflows/release.yml:744-745`) runs `cosign sign-blob` in keyless mode
(`.github/workflows/release.yml:811`) and publishes a sibling `.sigstore.json`
bundle per asset. That is a Sigstore supply-chain signature: it says nothing
about Gatekeeper, Developer ID or Apple's notary service.

### 1.3 Published macOS assets

**Measured release.** GitHub release id `468753201`, tag `v11.0.1`, commit `2565f712` — the release current when this page was written. <!-- version-stale:allow -->

The three macOS archives of that release, with the digests as published:

| Asset | SHA-256 |
| :--- | :--- |
| `webfang-aarch64-apple-darwin.tar.gz` | `0139074ebd6a10210448244472735cf7026123b76c07eb6edd66d055987f9df8` |
| `webfang-mcp-aarch64-apple-darwin.tar.gz` | `50ac8e08c1f4cad51c4650d6bcb651c4ed315c35d3b13183fa2477f303a7af37` |
| `webfang-mcp-stdio-aarch64-apple-darwin.tar.gz` | `100bd78130e229f6870e4c53ffb5bdb50f817acfa9daa74750c0e38d7862f2e1` |

**Consequence for the plan below:** those digests are a property of the archive
bytes, and a code signature modifies the enclosed binary. The first signed
release therefore publishes three *different* digests. `SHA256SUMS.txt` follows
automatically — it is generated downstream from whatever the build produced
(`- name: Generate SHA256 checksums`, `.github/workflows/release.yml:572`) — but
any pin of the three values above (a script, a package recipe, a blog post) goes
stale the moment signing ships.

### 1.4 The macOS job that actually ran

| Fact | Value |
| :--- | :--- |
| job id | `144850541552` |
| run | `47276013266`, attempt 1 |
| job name as the log states it | `Complete job name: Build aarch64-apple-darwin` |
| commit the job checked out | `2565f712c554bee066bc8402563852d21a3d0f56` — the commit these measurements were taken at |
| `macos-latest` resolved to | `Image: macos-26-arm64`, `Version: 20261130.0538.1`, `macOS 26.7.2` |
| `GITHUB_TOKEN` permissions the log shows | `Contents: read`, `Metadata: read` |
| signing markers in the log | `grep -cE 'codesign\|notari\|Developer ID\|keychain'` → `0`, exit status 1 |
| Xcode references in the log | `grep -icE 'xcode'` → `0` |
| downloaded log | `/home/xavi/ronda12-evidence/A/01-macos-job-log.txt` |
| log length | 2042 lines (`wc -l`) |
| log SHA-256 | `9e399ff34b87b1174d4ea6619851aeffc61f6da20d93757965ef6ace5bc59340` |

So the job that built and published the macOS artifacts invoked no Apple
signing tool and no Xcode tool at all. The log lives outside the repository, so
this evidence is not reproducible from a clone; the digests above let anyone
holding the file check that it is the same record.

### 1.5 What users are told today

The generated release notes still instruct macOS users to remove the quarantine
attribute:

> on macOS the `com.apple.quarantine` flag must be cleared with
> `xattr -d com.apple.quarantine webfang` if Gatekeeper kills the first run.

— printed by the release-notes step (`.github/workflows/release.yml:1020`).

The same instruction in the narrative docs (not part of this page's edit
surface, and not edited here):

- `docs/src/installation.md:189-194` — the Gatekeeper note under "macOS (Apple Silicon)".
- `docs/src/installation.md:540` — the install checklist item.
- `docs/src/troubleshooting.md:27` — the row for *"cannot be opened because the developer cannot be verified"*.

An artifact Apple has notarized does not need that instruction. Its presence in
all four places is consistent with an unnotarized artifact and is **not** proof
that the binaries are unsigned — see NO MEDIDO-1.

### 1.6 The invariant a signing step must not break

`- name: Assert archive reproducibility invariants`
(`.github/workflows/release.yml:444`) calls
`scripts/check_archive_reproducibility.sh` with one `--expect-entry` per archive
(`.github/workflows/release.yml:469-472`). That script asserts, among other
container properties, *"Exactly one regular-file entry, no directories, no
symlinks, no Apple DoubleSidecar `._*` entries, no pax/zip64 extended records"*
(`scripts/check_archive_reproducibility.sh:25`).

A signing step may therefore **modify a binary in place** before compression,
but may not add a file to an archive, add a directory entry, or leave a `._*`
sidecar: any of those fails the reproducibility gate on the macOS leg, at
`release.yml:444`.

Nothing downstream re-executes the macOS binary — only the x86_64 Linux artifact
is executed, by design (`.github/workflows/release.yml:496-499`). A
signed-but-broken macOS binary therefore has **no** runtime assertion today;
whatever proves the signature has to be the new step itself (section 6).

---

## 2. What is missing, as a checklist

- [ ] **A temporary keychain step.** Import the Developer ID certificate, unlock
      the keychain, add it to the search list, and delete it again even on
      failure (`if: always()`).
- [ ] **The Developer ID Application certificate** as a base64-encoded PKCS#12
      archive, plus its import password.
- [ ] **A `codesign` step** that signs the three binaries in place under
      `target/aarch64-apple-darwin/release/`, placed **after** `Strip binaries
      (Linux/macOS)` and **before** `Compress (Unix, normalized)`.
- [ ] **A notarization submission** with App Store Connect API key credentials.
- [ ] **A stapling step**, if the artifact Apple accepts can carry a ticket — see
      NO MEDIDO-3 and NO MEDIDO-9.
- [ ] **A signature assertion inside the job**, so a silently unsigned release
      fails the build instead of shipping. There is none today, and no macOS
      runtime test to stand in for one.
- [ ] **Six repository secrets** (section 3). Zero exist today
      (`grep -cE 'secr[e]ts' .github/workflows/release.yml` → `0`).
- [ ] **The release-notes and docs change** that drops the `xattr` instruction
      (`.github/workflows/release.yml:1020`, `docs/src/installation.md:189-194`
      and `:540`, `docs/src/troubleshooting.md:27`).
- [ ] **A decision on the artifact format.** The pipeline produces `.tar.gz`
      (`.github/workflows/release.yml:227`); Apple's own worked example submits a
      `.zip` (section 4.1). Whether `notarytool` accepts a `.tar.gz` is
      NO MEDIDO-3, so this is decided from Apple's tool, not from a guess here.

---

## 3. The secret names that would be needed

**None of these exists.** They are **proposed** names, derived from the steps
that would have to be added, and must not be mistaken for something the
repository already has. The release workflow reads no repository secret today
(`grep -cE 'secr[e]ts' .github/workflows/release.yml` → `0`), and no workflow
file mentions any `APPLE_`-prefixed name.

| Proposed name | What it carries | Read by the proposed step |
| :--- | :--- | :--- |
| `APPLE_ISSUER_ID` | App Store Connect API **issuer** UUID (the submission's `--issuer`) | notarization submission |
| `APPLE_KEY_ID` | App Store Connect API **key** id (the submission's `--key-id`) | notarization submission |
| `APPLE_PRIVATE_KEY` | the `AuthKey_<KEY_ID>.p8` key contents (the submission's `--key`) | notarization submission |
| `APPLE_DEVELOPER_ID_APPLICATION_P12_BASE64` | the Developer ID Application certificate exported as a PKCS#12 archive, base64-encoded | keychain step |
| `APPLE_DEVELOPER_ID_APPLICATION_P12_PASSWORD` | the password that archive was exported with | keychain step |
| `APPLE_KEYCHAIN_PASSWORD` | the password for the temporary keychain the step creates | keychain step |

Why these six and no others: the App Store Connect API triple is what the
notarization tool takes on its command line (§4.1), the PKCS#12 archive plus its
password is what `security import` needs, and the keychain password is what
`security create-keychain` sets. Anything beyond this list would be a guess
dressed as a requirement.

Two measured facts keep this section honest:

- The repository already has a mechanism for exactly this kind of material, and
  uses it elsewhere: `release-plz.yml` reads a GitHub App id and private key
  through repository secrets (`.github/workflows/release-plz.yml:101-102`).
  Repository secrets are the established shape here; the release workflow is
  simply not a consumer of it.
- Whether these six names are free in this repository's secret store is
  NO MEDIDO-7.

---
