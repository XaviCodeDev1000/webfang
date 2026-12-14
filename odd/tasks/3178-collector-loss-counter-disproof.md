# #3178 — Disproof of `R2-collector-loss-counter-never-incremented`

**The finding, verbatim** (escalated by the native review `review-f6803e8a8f18b4a6` of #3163, whose
claim is restated in the body of #3178):

> The loss quantification counter added for #3163 is never incremented, so panic-induced page loss
> always reports 0 URLs lost.

**Verdict: the claim is false in whole.** It has three checkable parts and all three fail: the
counter it names is base code seven months older than the slice, that counter *is* incremented on
the only path that feeds the collector, and the panic path reports a non-zero, two-dimensional
count that two tests pin.

**No code change is owed.** This record is the deliverable: no source, test, `docs/`, `.github/` or
`CHANGELOG.md` file was touched.

## Evidence base — which trees were read, and why

Line numbers below are always pinned to the commit they were read from (`path:line @ <commit>`),
so a citation names an immutable blob rather than a moving file.

| Label | Ref | `crates/webfang_core/src/application/crawler/collector.rs` |
| --- | --- | --- |
| **base** | `b68e67f3` — `git merge-base b68e67f3 fix/t13-crawler-robustness` returns `b68e67f3`, so it is the slice's own base | 341 lines |
| **slice tip** | `fix/t13-crawler-robustness` = `314a7422` | 476 lines |
| **this tree** | `docs/3181-catch-up` after `git merge origin/main` | byte-identical to **base** |

Two facts decide how the claim has to be read, so they are established first.

### F1 — the #3163 slice is not merged into `main`

```console
$ for c in ad52b12e f7948eec 5e4ffc21; do printf '%s ancestor-of-origin/main: ' $c; \
    git merge-base --is-ancestor $c origin/main && echo YES || echo NO; done
ad52b12e ancestor-of-origin/main: NO
f7948eec ancestor-of-origin/main: NO
5e4ffc21 ancestor-of-origin/main: NO

$ git branch -a --contains ad52b12e
+ fix/t13-crawler-robustness
  remotes/origin/fix/t13-crawler-robustness

$ git diff b68e67f3 HEAD -- crates/webfang_core/src/application/crawler/collector.rs | wc -l
0
```

So `main` (and this tree) still carries the **base** collector: no loss quantification exists there
at all. Everything the finding calls "added for #3163" lives only on `fix/t13-crawler-robustness`.

### F2 — the claim quotes a state of the slice that its own next commit already replaced

```console
$ for c in f7948eec 5e4ffc21 ad52b12e; do printf '%s parent=%s  %s\n' $c "$(git rev-parse --short $c^)" "$(git log -1 --format=%s $c)"; done
f7948eec parent=b68e67f3  fix(crawler): fail loudly on lost pages, poisoned locks and checkpoint write failures (#3163)
5e4ffc21 parent=f7948eec  chore(crawler): document the ledger, counter and Relaxed invariants the review escalated (#3163)
ad52b12e parent=5e4ffc21  fix(crawler): count the pages the collector worker lost, not the URLs handed over (#3163)
```

The wording quoted by the finding (`"all {handed} URL(s) handed to the collector were lost with
it"` at `:228`, assertion at `:413`) is exactly the `5e4ffc21` blob:

```console
$ git show 5e4ffc21:crates/webfang_core/src/application/crawler/collector.rs | grep -n 'handed\|URL(s)'
207:    /// absent (#3163). The count of URLs handed to the collector travels with
220:                let handed = self.counter.load(Ordering::Relaxed);
221:                error!(error = %e, handed, "results collector worker panicked");
222:                // `handed` counts every URL this collector accepted onto the
226:                // estimate — the wording says "handed" for that reason.
228:                    "results collector worker panicked: {e} — all {handed} URL(s) handed to the collector were lost with it"
397:    /// number of pages handed over is the only evidence of the size of the loss
413:            error.to_string().contains("2 URL(s)"),
```

The verdict below is therefore checked on **both** states of the slice: the quoted one
(`5e4ffc21`) and the branch tip (`314a7422`).

## Claim 1 — "the loss quantification counter added for #3163"

**FALSE.** The counter the finding points at is not a #3163 addition; it is base code, and it is
older than the slice by roughly seven months.

The field and its increment are both present in the slice's own base commit:

```console
$ git show b68e67f3:crates/webfang_core/src/application/crawler/collector.rs | grep -n 'counter'
68:    counter: Arc<AtomicUsize>,
77:            counter: Arc::clone(&self.counter),
97:        let counter = Arc::new(AtomicUsize::new(0));
101:        let _counter_clone = Arc::clone(&counter);
124:            counter,
139:        self.counter.load(Ordering::Relaxed) >= max_pages
145:        self.counter.load(Ordering::Relaxed)
161:        // Every message on this channel is a success URL; update the counter
163:        self.counter.fetch_add(1, Ordering::Relaxed);
```

The increment is not new either — this is the commit that introduced the statement, dated
2026-04-20, while the #3163 slice is dated 2026-11-29..30:

```console
$ git log --follow -S'self.counter.fetch_add(1, Ordering::Relaxed);' --oneline -- crates/webfang_core/src/application/crawler/collector.rs
1f908351 refactor(core): prune the Phase 0 dead_code wall (#1114)
1b8ba595 fix(mcp,exporter,crawler): MCP test wiring, try_send counter, Auto detection order (#246)
9b5107f3 refactor: architecture split + mpsc results collector

$ git log -1 --format='%H %ad %s' --date=short 9b5107f3
9b5107f3d6e4f062887b4e8740530a3e2b3db59c 2026-04-20 refactor: architecture split + mpsc results collector

$ git show 9b5107f3:src/application/results_channel.rs | grep -n 'counter: Arc<AtomicUsize>\|fetch_add'
78:    counter: Arc<AtomicUsize>,
166:            self.counter.fetch_add(1, Ordering::Relaxed);
```

None of `9b5107f3`, `1b8ba595`, `1f908351` is a #3163 commit; the slice's commits are
`f7948eec`, `5e4ffc21` and `ad52b12e`.

**What #3163 actually added** is a *second*, differently-named counter — `collected` — and it is
declared as such, next to the untouched base field:

```console
$ git show fix/t13-crawler-robustness:crates/webfang_core/src/application/crawler/collector.rs | sed -n '64,75p'
pub struct ResultsCollector {
    /// Sender para producir mensajes (clonado para cada worker)
    tx: mpsc::Sender<CrawlMessage>,
    /// Contador atómico para verificar max_pages sin lock
    counter: Arc<AtomicUsize>,
    /// Pages the worker actually collected. `counter` counts what was handed to
    /// the channel; this one counts what the worker turned into a page, so a
    /// panic reports real loss instead of hand-off (#3163).
    collected: Arc<AtomicUsize>,
    /// Handle del worker para esperar terminación
    handle: Option<JoinHandle<Vec<DiscoveredUrl>>>,
}
```

`counter` — the field the finding's name and "added for #3163" refer to — is at `collector.rs:68 @
fix/t13-crawler-robustness`, the same line number and the same declaration as `collector.rs:68 @
b68e67f3`.

## Claim 2 — "is never incremented"

**FALSE under both readings of "the counter".**

### Reading A: "the counter" = `counter` (the field the finding names)

It is incremented on every hand-off, and the incrementing method is byte-identical between the
base and the reviewed slice — proven by diffing the whole extracted function, not by eyeballing it:

```console
$ diff <(git show b68e67f3:crates/webfang_core/src/application/crawler/collector.rs \
          | sed -n '/pub(crate) async fn send(/,/^    }/p') \
       <(git show fix/t13-crawler-robustness:crates/webfang_core/src/application/crawler/collector.rs \
          | sed -n '/pub(crate) async fn send(/,/^    }/p')
$   # (no output: send() is byte-identical between base and the #3163 branch)
```

The function, on both refs:

```console
$ git show b68e67f3:crates/webfang_core/src/application/crawler/collector.rs | sed -n '157,165p'
    pub(crate) async fn send(
        &self,
        msg: CrawlMessage,
    ) -> Result<(), Box<mpsc::error::SendError<CrawlMessage>>> {
        // Every message on this channel is a success URL; update the counter
        // synchronously for is_full() checks.
        self.counter.fetch_add(1, Ordering::Relaxed);
        self.tx.send(msg).await.map_err(Box::new)
    }
```

`send` is the only writer of `counter`: the candidate blob contains exactly one
`self.counter.fetch_add` (`:174 @ fix/t13-crawler-robustness`) and three reads — `is_full` at `:150`,
`len` at `:156`, and the panic arm of `collect` at `:242` — and no `try_send` path touches this
counter.

### Reading B: "the counter" = the field #3163 added (`collected`)

It is incremented too, once per page the worker turns into a result, inside the worker loop:

```console
$ git show fix/t13-crawler-robustness:crates/webfang_core/src/application/crawler/collector.rs | sed -n '102,124p'
        let counter = Arc::new(AtomicUsize::new(0));
        // The worker's own tally: pages it actually collected, which is what a
        // panic destroys. `counter` above is a hand-off tally used by
        // `is_full`, so the two differ whenever the channel holds URLs the
        // worker never turned into a page (#3163).
        let collected = Arc::new(AtomicUsize::new(0));
        let vec_capacity = max_capacity.unwrap_or(capacity);

        // Worker dedicado que posee el receiver y el Vec final
        let collected_in_worker = Arc::clone(&collected);
        #[allow(clippy::disallowed_methods)]
        let handle = tokio::spawn(
            async move {
                let mut results = Vec::with_capacity(vec_capacity);

                // El bucle termina cuando rx se cierra (todos los tx muertos)
                while let Some(CrawlMessage::Success(url)) = rx.recv().await {
                    debug!("Collected: {}", url.url);
                    results.push(url);
                    collected_in_worker.fetch_add(1, Ordering::Relaxed);
                }
```

The test-only panicking worker increments it the same way
(`collected_in_worker.fetch_add(1, Ordering::Relaxed);` at `:199 @ fix/t13-crawler-robustness`,
inside `ResultsCollector::with_panicking_worker`, declared `#[cfg(test)]` at `:185`).

## Claim 3 — "panic-induced page loss always reports 0 URLs lost"

**FALSE on both states of the slice.**

### Tip state (`314a7422`)

The panic arm reads **two** counters and reports both; nothing is hardcoded and neither number can
collapse to a constant:

```console
$ git show fix/t13-crawler-robustness:crates/webfang_core/src/application/crawler/collector.rs \
    | sed -n '/pub async fn collect(/,/^    }/p'
    pub async fn collect(mut self) -> Result<Vec<DiscoveredUrl>, CrawlError> {
        // Cerrar el canal - el worker recibirá None y terminará
        drop(self.tx);

        // A clone carries no handle: nothing was ever collected through it.
        let Some(handle) = self.handle.take() else {
            return Ok(Vec::new());
        };
        match handle.await {
            Ok(results) => Ok(results),
            Err(e) => {
                // Two different numbers, deliberately not merged: pages the
                // worker had already collected — the real losses — and URLs it
                // was handed but never turned into a page. Reporting the
                // hand-off count as lost pages was the defect (#3163).
                let collected = self.collected.load(Ordering::Relaxed);
                let handed = self.counter.load(Ordering::Relaxed);
                let never_collected = handed.saturating_sub(collected);
                error!(
                    error = %e,
                    collected,
                    never_collected,
                    "results collector worker panicked"
                );
                Err(CrawlError::Internal(format!(
                    "results collector worker panicked: {e} — the worker had collected {collected} page(s) and they were lost with it; {never_collected} more URL(s) were accepted but never collected"
                )))
            },
        }
    }
```

Both numbers are pinned by tests on the same file, using an injected panicking worker, and every
assertion is non-zero:

```console
$ git show fix/t13-crawler-robustness:crates/webfang_core/src/application/crawler/collector.rs \
    | grep -n 'async fn issue_3163\|msg.contains("collected 2 page(s)")\|more URL(s) were accepted but never collected\|Five URLs are handed over'
251:                    "results collector worker panicked: {e} — the worker had collected {collected} page(s) and they were lost with it; {never_collected} more URL(s) were accepted but never collected"
422:    async fn issue_3163_panicking_collector_quantifies_the_urls_it_lost() {
435:            msg.contains("collected 2 page(s)"),
439:            msg.contains("0 more URL(s) were accepted but never collected"),
446:    /// Five URLs are handed over, the worker turns two of them into pages and
451:    async fn issue_3163_collector_reports_worker_losses_not_hand_off() {
468:            msg.contains("collected 2 page(s)"),
472:            msg.contains("3 more URL(s) were accepted but never collected"),
```

The second test is the direct refutation of "reports 0": five URLs handed over, the worker collects
two and dies, and the message must say `collected 2 page(s)` and `3 more URL(s) were accepted but
never collected`.

### Quoted state (`5e4ffc21`)

Even in the state the finding quotes, the number came from the same base counter that `send`
increments, and a test pinned it to a non-zero value:

```console
$ git show 5e4ffc21:crates/webfang_core/src/application/crawler/collector.rs | sed -n '219,229p'
            Err(e) => {
                let handed = self.counter.load(Ordering::Relaxed);
                error!(error = %e, handed, "results collector worker panicked");
                // `handed` counts every URL this collector accepted onto the
                // channel, not only the ones the worker had already drained.
                // On a panic the channel dies with the worker, so every
                // accepted URL is lost and the count is exact rather than an
                // estimate — the wording says "handed" for that reason.
                Err(CrawlError::Internal(format!(
                    "results collector worker panicked: {e} — all {handed} URL(s) handed to the collector were lost with it"
                )))
```

with the test at `:413 @ 5e4ffc21` asserting `error.to_string().contains("2 URL(s)")` for a
collector that panics after two handed URLs. `handed` cannot be 0 there whenever a page was lost
through the collector: `send` increments **before** `tx.send(...).await`, so any URL that reached
the collector is already counted before the worker can die. The only case where the message says
`0` is a collector that received nothing — which is exact, not a lost count.

## What the counters actually count — stated from the symbols

| Field | Where it is incremented | What it counts | What it does **not** count |
| --- | --- | --- | --- |
| `counter` (`collector.rs:68 @ b68e67f3`, unchanged at `:68 @ fix/t13-crawler-robustness`) | `send`, `collector.rs:163 @ b68e67f3` / `:174 @ fix/t13-crawler-robustness`, **before** `tx.send(..).await` | hand-offs accepted by the collector API — used as the `max_pages` gauge by `is_full` (`:139 @ b68e67f3`, `:150 @ fix/t13-crawler-robustness`) and returned by `len`/`is_empty` (`:145 @ b68e67f3`, `:156 @ fix/t13-crawler-robustness`) | pages the worker turned into results (the worker loop has no `counter` update; see the comment `// Counter already updated in send()` at `:113 @ b68e67f3`); URLs never passed to `send`; a hand-off whose `tx.send` later fails on a closed channel still counted (the increment precedes the await) — an over-count by construction |
| `collected` (`collector.rs:72 @ fix/t13-crawler-robustness`, added by the slice) | worker loop after `results.push(url)`, `:123 @ fix/t13-crawler-robustness`; test-only panicking worker, `:199` | pages the worker actually collected — read **only** in `collect()`'s panic arm (`:241 @ fix/t13-crawler-robustness`) | URLs still sitting in the channel, URLs never handed over, pages lost before they reach the collector (rate limit, cancellation, a stage upstream of `ResultsCollector`) |

Neither counter is a global loss ledger: both are local to one `ResultsCollector` and both are read
only when the worker's `JoinHandle` yields an error.

**On `main` (this tree) neither number exists:** `collect()` logs `error!("Worker panicked: {}", e)`
and returns `Vec::new()` (`collector.rs:179-180 @ b68e67f3`, identical at `HEAD` — the whole body
of `collect` is `:170-186 @ b68e67f3`), so the base behaviour is a silent empty success, not "0
URLs lost" printed as a count.

## Residual truth (stated, not owed)

1. **"Reports 0" is true on `main`, in the sense of reporting nothing.** The base `collect()`
   collapses a panicked worker into an empty `Vec` with one log line (`:179-180 @ b68e67f3`), which
   is exactly the defect the unmerged slice fixes. It is a property of `main`, not of the #3163
   candidate, and not a regression introduced by it.
2. **The quoted state over-counted.** `handed` includes URLs the worker never drained *and* sends
   that failed on a closed channel, so "all N URL(s) … were lost" was an upper bound even though
   the code comment at `:222-226 @ 5e4ffc21` called it exact. The slice itself superseded that
   wording in `ad52b12e` by splitting the number in two; the residual is only that the pre-fix
   wording was an estimate labelled as exact.
3. **One-page window in the tip form, by inference from code order.** `collected` is incremented
   *after* `results.push(url)` (`:122-123 @ fix/t13-crawler-robustness`), so a panic landing
   exactly between those two statements would report one page fewer than the worker held. Not
   measured, not test-reachable with `with_panicking_worker` (it panics outside the loop), and not
   a basis for the finding as written.
4. **The finding is right that a counter needs an increment.** It is wrong about *which* counter,
   about *whether* it is incremented, and about the reported value.

## Unverified (not asserted anywhere above)

- **The review artifact itself.** `review-f6803e8a8f18b4a6` was not read in this session; the claim
  text is taken from the body of #3178, and the SHA the review was raised against is therefore not
  confirmed here.
- **Which commit the finding's line numbers refer to.** That `:228`/`:413` are `5e4ffc21` is
  inferred from the quoted wording matching that blob exactly (and from #3178's own `sed -n
  '157,164p'`/`grep -n 'URL(s)'` output); the review record is the only thing that would make it
  certain.
- **Runtime behaviour of the counters.** No test, build or suite was run for this record (#3178 owes
  none, and the parent authorized none); every statement about the tests above is a reading of the
  assertions in the blob, not an observed test run.
- **`Relaxed` visibility across threads.** Both counters use `Ordering::Relaxed`
  (`:123,150,156,174,199,241,242 @ fix/t13-crawler-robustness`); whether that is sufficient for the
  `is_full` gauge under the crawl's real contention is not measured here and is out of scope for
  the disproof.
