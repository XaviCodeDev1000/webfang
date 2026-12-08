# Per-abandonment backup slots (#3333)

Branch: `fix/backup-slots` · Delivery: one PR, left OPEN unmerged (owner
order 2026-12-08: batch merge at the end). NOTE: this issue carries no
`status:approved`/`type:*` labels at HEAD — the PR metadata gate stays red
until the maintainer labels it at merge time. · Test runner:
`cargo test -p webfang_core --lib`.

## Specs

S1 — "A second abandonment whose `.bak` holds other bytes records the
marker and the next destructive write refuses, naming the path."

S2 — "A second abandonment whose `.bak` holds **these** bytes does not arm
a false refusal."

S3 — "`a_torn_tail_reopens_when_a_backup_already_exists` and
`a_preexisting_backup_still_allows_the_destructive_step` still pass
unchanged."

S4 — "Behavioural test that fails if the guard is removed."

Shape (issue): "A per-abandonment backup name instead of a single fixed
sibling… chosen by trying `write_new`/`create_new` until an unused name
is found. The ledger then records only when no backup could be written
**for these bytes**."

## Tasks

- T1 RED — slot tests failing at HEAD `055edb971` (second abandonment
  silently returns on a readable foreign `.bak`).
- T2 GREEN — bounded backup slots (`.bak`, `.bak-1`, `.bak-2`); marker
  only when no slot holds/writes these bytes; pinned suites stay green.
- T3 Close — verification battery + local gate, PR opened unmerged.

## Log

L1 — Owner (2026-12-08): "adelante de ahora en adelante no me preguntes mas
hasta terminar todo y esta vez deja las pr' abiertas sin merge y cuando
terminas mergeamos todas las pr's"

L2 — Triage at HEAD `055edb971`: `preserve_abandoned_bytes` returns early
on a READABLE `.bak` without comparing bytes — a foreign abandonment's
backup silently "protects" bytes it does not hold, and no marker arms.
The torn-tail reopen path (`preserve_abandoned_or_refuse` + truncate)
depends on that early return for its second-tear availability, which is
why the naive arm-on-any-`.bak` was rejected in #3316.

L3 — Design: three deterministic slots per artifact (`.bak`, `.bak-1`,
`.bak-2` — bounded, so a long-lived export cannot grow backups without
limit; numbering stable across processes). Preserve walks slots: equal
bytes → clear + return (already protected); different/unreadable → next
slot; free slot → `write_backup` (seam preserved) → clear + return;
write failure → warn + marker + return (today's behaviour); all slots
foreign → warn + marker (S1). The marker's meaning stays per-path and
its only source stays a failed/absent backup *for these bytes*.
Two existing refusal tests change expectation deliberately, documented
in the PR: the directory-named slot falls through to the next slot
instead of arming, and a readable foreign `.bak` no longer leaves a
marker armed once the bytes land in their own slot. The two tests the
issue names as must-not-change pass unmodified.

L4 — RED observed (commit 1 `15885947`): second abandonment silently
returned on a readable foreign `.bak` (no slot written, no marker armed);
the two must-not-change pins stayed green throughout. GREEN: three
deterministic slots (`.bak`, `.bak-1`, `.bak-2` — bounded retention,
stable numbering); equality is the only proof a slot protects these
bytes, and it spends any marker armed for other, superseded bytes; all
slots foreign → warn + marker (the refusal the next overwrite consults).
Two pre-existing refusal tests changed expectation deliberately (the
directory slot falls through instead of arming; a foreign readable
`.bak` no longer leaves the marker untouched once the bytes land in
their own slot) — both re-documented at their sites; the two tests the
issue names as must-not-change pass unmodified, as does torn-tail
recovery (second tear now backs up into slot 1 and still reopens).
Suites: refusal 10/10, record_store 41/41, resume 44/44, tail_window
6/6. Golden regenerated. Local gate GREEN (PASS=51 FAIL=0 SKIP=2, exit 0). Risk:
item 1 — irreversible data, both directions (false refusal blocks a
write loudly; bounded slots mean a fourth distinct abandonment arms the
refusal until an operator clears a slot, by design). Native assess over
the committed range: medium / `under_budget`, `review_due=false` — no
review lifecycle for this candidate. PR opened unmerged per the batch
order.
