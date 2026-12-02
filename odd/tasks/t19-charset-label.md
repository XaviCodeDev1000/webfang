# T19 — decode the charset label the way servers actually write it (#3183)

Issue #3183 (`status:approved`, `type:bug`). Branch `fix/3183-charset-label` from `main@7e8d2474`. Worktree `/home/xavi/Projects/Rust/webfang-worktrees/fix-3183-charset-label`.

## Specs

**S1** (owner, verbatim): "un helper privado decode_by_content_type usado por LOS DOS sitios, case-insensitive, espacios opcionales, quoted o no, fallback UTF-8, cap intacto".

**S2** (owner, verbatim): "el prescan de `<meta charset>` FUERA". It inserts a stage between the body read and the HTML parse and needs its own decided slice.

**S3** (issue acceptance): a `windows-1252` body served with `Content-Type: text/html; Charset=Windows-1252` decodes to the correct characters end to end — exit 0 and the expected glyph in the output. A twin test covers `charset = windows-1252`.

**S4** (issue acceptance): both call sites go through the one helper — a test that fails if either site kept its own parser.

**S5**: the 50 MiB cap and the UTF-8 fallback still hold for a body with no charset label.

**S6**: gates green, then one PR with `Closes #3183`. No enqueue, no merge.

## Measured baseline (verified with codedb, do not re-derive)

The parse is duplicated byte for byte:

- `crates/webfang_core/src/domain/body_cap.rs`, `read_body_capped` (`domain`, line ~45): `split(';')` → `part.trim()` → `strip_prefix("charset=")` → `trim_matches('"')` → lowercase, default `"utf-8"`.
- `crates/webfang_core/src/infrastructure/downloader/wreq_downloader.rs`, `read_body_bounded` (line ~355): identical code, `encoding_rs::` fully qualified.

Both call `Encoding::for_label(...).unwrap_or(UTF_8).decode(&buf)`. Because the match is exact and case-sensitive, `Charset=Windows-1252` and `charset = windows-1252` both miss, and the body silently decodes as UTF-8 (mojibake, no diagnostic).

File sizes before the change: `body_cap.rs` 141 lines, `wreq_body.rs` 128, `wreq_downloader.rs` 575 (already above the 500-line ceiling, so it is ratchet-grandfathered: this change must not widen it).

## Tasks

- T1 · S3,S4 · RED: the E2E pair and the per-site test, observed failing on the current code · commit
- T2 · S1,S2,S5 · GREEN: one `pub(crate) fn decode_by_content_type(&HeaderMap, &[u8]) -> String` in `domain/body_cap.rs`, called by both sites; their local parsers deleted · commit
- T3 · S6 · inventory + golden + gates, PR `Closes #3183` · commit

## Log

- L1 — Owner assignment (verbatim): "Tu proximo slice: T19, issue #3183 (ya status:approved). Leelo entero." Scope, S1 and S2 are quoted above; the issue body carries the acceptance criteria.
- L2 — Worktree: created from `main@7e8d2474` under `webfang-worktrees/`, bootstrap (5-line env, `.env`, `direnv allow`) done by the owner's bootstrap agent; identity manifest written with `scripts/worktree_identity.sh`; `codedb` reindexed (`root` = this tree, `head` 7e8d2474). Isolation reports `own-registered-target`.
