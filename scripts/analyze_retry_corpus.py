#!/usr/bin/env python3
"""Versioned analysis for the #3313 step-2 Retry-After measurement run.

Pre-registered before any measurement run (issue #3313, status comment and
amendment of 2026-12-11). The parameters below are FIXED for the run; the
CLI flags exist only so tests can shrink the bootstrap, and whatever values
are used are echoed into the output JSON.

Input: one or more `--trace-file` JSONL files (FileTraceLayer output).
Only classified ladder records are read, identified by `message`:

- "retrying after HTTP status"          (status retry record)
- "transport failure fetching URL — retrying" (transport retry record)
- "attempt outcome"                     (attempt outcome)

Definitions (fixed by the pre-registration):

- Header-present: the record carries a `requested_ms` field. Absence is the
  signal (never a defaulted 0), matching the emitters.
- Clamped: `clamped == true` on a status retry record (the ceiling cut the
  header; `requested_ms > honored_ms`).
- Over-ceiling share: clamped records / all 429 status-retry records.
- Clamped-retry success: sequential join inside one span — a clamped
  retry record's next classified request event (status retry, transport
  retry or outcome, in file order within the same `span_id`) decides it:
  an outcome of `success` counts as success; another retry record counts
  as not-success (that attempt did not succeed); no following event is
  unresolved and excluded from the denominator.
- Unjoinable records: a clamped retry with no following classified event
  in its span (truncated trace) is counted in `clamped_unresolved` and
  excluded from every denominator; retry records that end a span are
  counted in `unjoinable_retry_records`. Reporting only — no metric or
  decision uses them beyond that exclusion (already the behaviour).
- Success = 2xx outcome; 429 and 503 are analysed separately; `attempt`
  is 0-based on this ladder. The PR-1c diagnostic below is evaluated on
  the 429 series (the series whose header semantics are defined before
  PR-1b); the all-status series is reported for transparency.

Bootstrap (fixed): cluster resampling by `host` (the unit is the host;
all records of a drawn host enter with multiplicity), B=10000 replicates,
95% percentile intervals (nearest-rank), seed 20261211 via
`random.Random` (Mersenne Twister; `random()` sequences are reproducible
across CPython versions). The homogeneity p-value for the PR-1c trigger
uses null-centred replicates: each replicate's per-attempt fraction is
recentred to the pooled fraction, f'_a = f_rep(a) - f_obs(a) + pooled_obs,
so the replicate ranges are pure noise under homogeneity (the observed
per-attempt spread is removed, not baked in), and p is the share of
centred ranges >= the observed range (with +1 smoothing).

Decision rules (fixed by the amendment): every threshold is applied to
the bootstrap interval, not the point estimate. Clamp-and-retry is
abandoned only if the upper bound of clamped-retry success is < 50%;
"build nothing" only if the upper bound of the over-ceiling share is
< 5%. PR-1c triggers iff ALL of: (a) attempts 0/1/2 each have >=200
logged 429 retries; (b) the max-min header-fraction spread exceeds
10pp; (c) the host-cluster bootstrap homogeneity p < 0.01 (null-centred,
see Bootstrap above); (d) the same spread AND p computed on the
restricted set — hosts present at attempts 0, 1 and 2 — also exceed
10pp / fall below 0.01. The restricted diagnostic is only evaluable
with >=20 restricted hosts and >=200 restricted retries per attempt;
below that floor the diagnostic state is `not_evaluable` (never
"not_triggered"): the header fraction is not extrapolated to the
final attempt, and any policy decision depending on it stays
inconclusive with current behaviour kept. Thresholds (10pp, p<0.01)
are fixed and are not tuned on simulation results. Minimum-evidence
gates:
>=400 429 retry records, >=100 resolved clamped retries, >=20 hosts with
clamped retries — below them the verdict is inconclusive regardless.
503 is descriptive only; no threshold applies to it.

Coverage and cost (additive, report-only — no decision reads it): the
`coverage_and_cost` section counts URLs with a terminal outcome, URLs ended
in 2xx (the `success` outcome, including first-attempt successes, which
leave exactly one outcome record), coverage over those URLs, total retry
`delay_ms`, per-span durations from event timestamps, retry records in
spans that did not end in success, and the "mark rate-limited without
retrying" counterfactual scoped to clamped 429s (`requested_ms` over the
ceiling): lost URLs are triggered spans that would still have ended in
success, and time/attempts saved are every retry from the first clamped
429 onward in triggered spans. Definitions and limitations (redirects are
not in the trace, so a retry record is an attempt, not a wire dial;
cancelled spans are excluded while #3467 is open) live in
`retry_corpus_coverage.py`.

Usage:
    scripts/analyze_retry_corpus.py [--seed N] [--bootstraps N] [--out F] TRACE.jsonl [...]
"""

import argparse
import importlib.util
import json
import random
import sys
from collections import Counter, defaultdict
from pathlib import Path

# Coverage/cost aggregates live in a sibling module (additive section only);
# loaded by path from this file's directory so the analyzer behaves the same
# as a script, as an imported module, and under coverage_sim's subprocess.
_cov_spec = importlib.util.spec_from_file_location(
    "retry_corpus_coverage", Path(__file__).resolve().parent / "retry_corpus_coverage.py"
)
coverage_mod = importlib.util.module_from_spec(_cov_spec)
_cov_spec.loader.exec_module(coverage_mod)

SEED = 20261211
BOOTSTRAPS = 10000
ALPHA = 0.05
ABANDON_SUCCESS_MAX = 0.50
BUILD_NOTHING_OVERCEIL_MAX = 0.05
PR1C_RANGE_PP = 10.0
PR1C_P_MAX = 0.01
MIN_PER_ATTEMPT_TRIGGER = 200
MIN_429_RECORDS = 400
MIN_CLAMPED_RESOLVED = 100
MIN_CLAMPED_HOSTS = 20

MSG_STATUS_RETRY = "retrying after HTTP status"
MSG_TRANSPORT_RETRY = "transport failure fetching URL — retrying"
MSG_OUTCOME = "attempt outcome"

# Per-host counter slots (fixed layout, see module docstring definitions).
SLOT_429_TOTAL = 0
SLOT_429_HEADER = 1
SLOT_429_CLAMPED = 2
SLOT_CLAMPED_RESOLVED = 3
SLOT_CLAMPED_SUCCESS = 4
SLOT_429_ATTEMPT = 5  # attempt a occupies slots 5+2a (total) and 6+2a (header)
SLOT_ALL_ATTEMPT = 11  # attempts 0..2 occupy slots 11+2a and 12+2a
NSLOTS = 17


def as_int(value):
    return int(value) if isinstance(value, (int, float)) else None


def load_records(paths):
    """Yield classified events grouped by span, in file order.

    Each event is a dict with kind in {status_retry, transport_retry,
    outcome} plus the typed fields this analysis reads. Spans are
    qualified by their source file (sorted-path index): `trace_id` and
    `span_id` are per-process counters in the trace format, so the same
    pair recurs in every input file of a multi-file run and must never
    join across files. Sorting the paths first also makes the result
    independent of argument order.
    """
    spans = {}
    order = []
    for file_index, path in enumerate(sorted(paths)):
        with open(path, encoding="utf-8") as fh:
            for line in fh:
                line = line.strip()
                if not line:
                    continue
                try:
                    rec = json.loads(line)
                except ValueError:
                    continue
                fields = rec.get("fields") or {}
                if fields.get("record") == "span_close":
                    continue
                message = rec.get("message")
                if message == MSG_STATUS_RETRY:
                    kind = "status_retry"
                elif message == MSG_TRANSPORT_RETRY:
                    kind = "transport_retry"
                elif message == MSG_OUTCOME:
                    kind = "outcome"
                else:
                    continue
                span_key = (
                    file_index,
                    rec.get("trace_id"),
                    rec.get("span_id") or fields.get("url"),
                )
                if span_key not in spans:
                    spans[span_key] = []
                    order.append(span_key)
                spans[span_key].append(
                    {
                        "kind": kind,
                        "host": fields.get("host") or "",
                        "attempt": as_int(fields.get("attempt")),
                        "status": as_int(fields.get("status")),
                        "requested_ms": as_int(fields.get("requested_ms")),
                        "clamped": fields.get("clamped") is True,
                        "outcome": fields.get("outcome"),
                        "ua_rotated": fields.get("ua_rotated") is True,
                        "delay_ms": as_int(fields.get("delay_ms")),
                        "timestamp_ms": coverage_mod.epoch_ms(rec.get("timestamp")),
                    }
                )
    return [spans[key] for key in order]


def host_counters(spans):
    """Aggregate the fixed counter slots per host (bootstrap units)."""
    per_host = defaultdict(lambda: [0] * NSLOTS)
    records_429 = 0
    records_503 = 0
    header_503 = 0
    requested_503 = []
    clamped_hosts = set()
    clamped_unresolved = 0
    dangling_retry_records = 0

    for events in spans:
        for i, ev in enumerate(events):
            counters = per_host[ev["host"]]
            if ev["kind"] == "status_retry":
                attempt = ev["attempt"]
                if attempt in (0, 1, 2):
                    counters[SLOT_ALL_ATTEMPT + 2 * attempt] += 1
                    if ev["requested_ms"] is not None:
                        counters[SLOT_ALL_ATTEMPT + 2 * attempt + 1] += 1
                if ev["status"] == 503:
                    records_503 += 1
                    if ev["requested_ms"] is not None:
                        header_503 += 1
                        requested_503.append(ev["requested_ms"])
                if ev["status"] != 429:
                    continue
                records_429 += 1
                counters[SLOT_429_TOTAL] += 1
                if ev["requested_ms"] is not None:
                    counters[SLOT_429_HEADER] += 1
                if attempt in (0, 1, 2):
                    counters[SLOT_429_ATTEMPT + 2 * attempt] += 1
                    if ev["requested_ms"] is not None:
                        counters[SLOT_429_ATTEMPT + 2 * attempt + 1] += 1
                if ev["clamped"]:
                    counters[SLOT_429_CLAMPED] += 1
                    clamped_hosts.add(ev["host"])
                    nxt = events[i + 1] if i + 1 < len(events) else None
                    if nxt is not None:
                        counters[SLOT_CLAMPED_RESOLVED] += 1
                        if nxt["kind"] == "outcome" and nxt["outcome"] == "success":
                            counters[SLOT_CLAMPED_SUCCESS] += 1
                    else:
                        clamped_unresolved += 1
            # transport_retry records carry no response/header semantics for
            # these metrics; they matter only as join successors (above).
        if events and events[-1]["kind"] in ("status_retry", "transport_retry"):
            dangling_retry_records += 1
    return (
        per_host,
        records_429,
        records_503,
        header_503,
        requested_503,
        clamped_hosts,
        clamped_unresolved,
        dangling_retry_records,
    )


def fractions(counters):
    """Point-estimate fractions from one counter vector."""
    def frac(total_slot, header_slot):
        total = counters[total_slot]
        return (counters[header_slot] / total) if total else None

    overceil = frac(SLOT_429_TOTAL, SLOT_429_CLAMPED)
    success = frac(SLOT_CLAMPED_RESOLVED, SLOT_CLAMPED_SUCCESS)
    attempts = [frac(SLOT_429_ATTEMPT + 2 * a, SLOT_429_ATTEMPT + 2 * a + 1) for a in range(3)]
    attempts_all = [frac(SLOT_ALL_ATTEMPT + 2 * a, SLOT_ALL_ATTEMPT + 2 * a + 1) for a in range(3)]
    return overceil, success, attempts, attempts_all


def percentile(sorted_values, q):
    if not sorted_values:
        return None
    idx = min(len(sorted_values) - 1, max(0, int(q * len(sorted_values))))
    return sorted_values[idx]


def bootstrap(per_host, seed, bootstraps, pooled_obs, attempts_obs):
    """Host-cluster bootstrap.

    Returns (over-ceiling samples, clamped-success samples, null-centred
    attempt-range samples). Centring: f'_a = f_rep(a) - f_obs(a) +
    pooled_obs, so under homogeneity every centred fraction has the same
    expectation (the pooled fraction) and the replicate ranges measure
    pure sampling noise — including host clustering, which the resampling
    preserves. Centring only by the pooled shift (the previous version)
    left the observed per-attempt spread in every replicate, making the
    p-value ≈ 0.5 regardless of effect size.
    """
    # Canonical cluster order: host-name sorted, so the bootstrap draws
    # do not depend on input file names or argument order.
    picked = [per_host[host] for host in sorted(per_host)]
    n_hosts = len(picked)
    rng = random.Random(seed)
    overceil_samples = []
    success_samples = []
    ranges = []
    for _ in range(bootstraps):
        draw = Counter(rng.choices(range(n_hosts), k=n_hosts))
        total = [0] * NSLOTS
        for idx, mult in draw.items():
            row = picked[idx]
            for s in range(NSLOTS):
                total[s] += row[s] * mult
        overceil, success, attempts, _attempts_all = fractions(total)
        if overceil is not None:
            overceil_samples.append(overceil)
        if success is not None:
            success_samples.append(success)
        present = [f for f in attempts if f is not None]
        if len(present) == 3 and pooled_obs is not None:
            centered = [f - attempts_obs[a] + pooled_obs for a, f in enumerate(attempts)]
            ranges.append(max(centered) - min(centered))
    return overceil_samples, success_samples, ranges


def ci95(samples):
    if not samples:
        return [None, None]
    ordered = sorted(samples)
    return [percentile(ordered, ALPHA / 2), percentile(ordered, 1 - ALPHA / 2)]


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("traces", nargs="+", help="--trace-file JSONL inputs")
    parser.add_argument("--seed", type=int, default=SEED)
    parser.add_argument("--bootstraps", type=int, default=BOOTSTRAPS)
    parser.add_argument("--out", help="write JSON here instead of stdout")
    args = parser.parse_args(argv)

    spans = load_records(args.traces)
    (
        per_host,
        n429,
        n503,
        header503,
        requested503,
        clamped_hosts,
        clamped_unresolved,
        dangling_retry_records,
    ) = host_counters(spans)
    if not per_host:
        print(json.dumps({"error": "no classified ladder records in input"}), file=sys.stderr)
        return 2

    total = [0] * NSLOTS
    for row in per_host.values():
        for s in range(NSLOTS):
            total[s] += row[s]
    overceil_pt, success_pt, attempts_pt, attempts_all_pt = fractions(total)

    pooled_obs_num = sum(total[SLOT_429_ATTEMPT + 2 * a + 1] for a in range(3))
    pooled_obs_den = sum(total[SLOT_429_ATTEMPT + 2 * a] for a in range(3))
    pooled_obs = (pooled_obs_num / pooled_obs_den) if pooled_obs_den else None
    overceil_samples, success_samples, centered_ranges = bootstrap(
        per_host, args.seed, args.bootstraps, pooled_obs, attempts_pt
    )
    overceil_ci = ci95(overceil_samples)
    success_ci = ci95(success_samples)

    # PR-1c homogeneity: centred-bootstrap p-value on the observed range.
    present = [f for f in attempts_pt if f is not None]
    range_obs = (max(present) - min(present)) if len(present) == 3 else None
    pooled_obs_num = sum(total[SLOT_429_ATTEMPT + 2 * a + 1] for a in range(3))
    pooled_obs_den = sum(total[SLOT_429_ATTEMPT + 2 * a] for a in range(3))
    pooled_obs = (pooled_obs_num / pooled_obs_den) if pooled_obs_den else None
    if range_obs is not None and pooled_obs is not None and centered_ranges:
        exceed = sum(1 for r in centered_ranges if r >= range_obs)
        homogeneity_p = (1 + exceed) / (len(centered_ranges) + 1)
    else:
        homogeneity_p = None

    # Host-restricted spread: hosts present at all three attempts (429 series).
    def restricted_range(slot_base):
        rows = [
            row
            for row in per_host.values()
            if all(row[slot_base + 2 * a] > 0 for a in range(3))
        ]
        if not rows:
            return None, 0
        fr = []
        for a in range(3):
            den = sum(r[slot_base + 2 * a] for r in rows)
            num = sum(r[slot_base + 2 * a + 1] for r in rows)
            fr.append(num / den if den else None)
        if any(f is None for f in fr):
            return None, len(rows)
        return max(fr) - min(fr), len(rows)

    # Restricted-set diagnostic state (fixed pre-registration amendment):
    # hosts present at all three attempts (429 series). Below the floor
    # (>=20 hosts and >=200 retries per attempt) the diagnostic is
    # "not_evaluable" — never reported as "not_triggered".
    restricted_per_host = {
        h: row
        for h, row in per_host.items()
        if all(row[SLOT_429_ATTEMPT + 2 * a] > 0 for a in range(3))
    }
    restricted_total = [0] * NSLOTS
    for row in restricted_per_host.values():
        for s in range(NSLOTS):
            restricted_total[s] += row[s]
    _ro, _rs, restricted_attempts_pt, _ra = fractions(restricted_total)
    restricted_n = [restricted_total[SLOT_429_ATTEMPT + 2 * a] for a in range(3)]
    restricted_evaluable = len(restricted_per_host) >= 20 and all(
        n >= MIN_PER_ATTEMPT_TRIGGER for n in restricted_n
    )
    if restricted_evaluable and all(f is not None for f in restricted_attempts_pt):
        pooled_r_num = sum(restricted_total[SLOT_429_ATTEMPT + 2 * a + 1] for a in range(3))
        pooled_r_den = sum(restricted_total[SLOT_429_ATTEMPT + 2 * a] for a in range(3))
        pooled_r = pooled_r_num / pooled_r_den if pooled_r_den else None
        _oc_r, _sc_r, centered_r = bootstrap(
            restricted_per_host, args.seed, args.bootstraps, pooled_r, restricted_attempts_pt
        )
        range_r_obs = max(restricted_attempts_pt) - min(restricted_attempts_pt)
        homogeneity_p_restricted = (
            (1 + sum(1 for r in centered_r if r >= range_r_obs)) / (len(centered_r) + 1)
            if centered_r
            else None
        )
    else:
        homogeneity_p_restricted = None

    range_restricted, n_restricted_hosts = restricted_range(SLOT_429_ATTEMPT)
    per_attempt_n = [total[SLOT_429_ATTEMPT + 2 * a] for a in range(3)]
    pr1c_triggered = bool(
        restricted_evaluable
        and range_obs is not None
        and all(n >= MIN_PER_ATTEMPT_TRIGGER for n in per_attempt_n)
        and range_obs * 100 > PR1C_RANGE_PP
        and homogeneity_p is not None
        and homogeneity_p < PR1C_P_MAX
        and range_restricted is not None
        and range_restricted * 100 > PR1C_RANGE_PP
        and homogeneity_p_restricted is not None
        and homogeneity_p_restricted < PR1C_P_MAX
    )
    pr1c_state = (
        "triggered" if pr1c_triggered else ("not_evaluable" if not restricted_evaluable else "not_triggered")
    )

    insufficient = []
    if total[SLOT_429_TOTAL] < MIN_429_RECORDS:
        insufficient.append(f"429 records {total[SLOT_429_TOTAL]} < {MIN_429_RECORDS}")
    if total[SLOT_CLAMPED_RESOLVED] < MIN_CLAMPED_RESOLVED:
        insufficient.append(
            f"resolved clamped retries {total[SLOT_CLAMPED_RESOLVED]} < {MIN_CLAMPED_RESOLVED}"
        )
    if len(clamped_hosts) < MIN_CLAMPED_HOSTS:
        insufficient.append(f"hosts with clamped retries {len(clamped_hosts)} < {MIN_CLAMPED_HOSTS}")

    abandon = (
        not insufficient
        and success_ci[1] is not None
        and success_ci[1] < ABANDON_SUCCESS_MAX
    )
    build_nothing = (
        not insufficient
        and overceil_ci[1] is not None
        and overceil_ci[1] < BUILD_NOTHING_OVERCEIL_MAX
    )
    if insufficient:
        verdict = "inconclusive"
    elif abandon:
        verdict = "abandon_clamp_candidate"
    elif build_nothing:
        verdict = "build_nothing_candidate"
    elif pr1c_triggered:
        verdict = "pr1c_required"
    else:
        verdict = "inconclusive"

    def pctile_of(values, q):
        if not values:
            return None
        ordered = sorted(values)
        return percentile(ordered, q)

    result = {
        "coverage_and_cost": coverage_mod.coverage_and_cost(spans),
        "parameters": {
            "seed": args.seed,
            "bootstraps": args.bootstraps,
            "confidence": 1 - ALPHA,
            "unit": "host (cluster bootstrap, percentile interval)",
            "preregistration": "issue #3313 status comment + amendment (2026-12-11)",
        },
        "inputs": {
            "files": [Path(p).name for p in sorted(args.traces)],
            "spans": len(spans),
            "unjoinable_retry_records": dangling_retry_records,
            "hosts": len(per_host),
        },
        "metrics_429": {
            "retry_records": total[SLOT_429_TOTAL],
            "header_fraction": (
                total[SLOT_429_HEADER] / total[SLOT_429_TOTAL] if total[SLOT_429_TOTAL] else None
            ),
            "overceiling_share": {"point": overceil_pt, "ci95": overceil_ci},
            "clamped_resolved": total[SLOT_CLAMPED_RESOLVED],
            "clamped_unresolved": clamped_unresolved,
            "clamped_success": {"point": success_pt, "ci95": success_ci},
            "attempts": {
                str(a): {
                    "n": per_attempt_n[a],
                    "header_fraction": attempts_pt[a],
                    "header_fraction_all_status": attempts_all_pt[a],
                }
                for a in range(3)
            },
            "attempt_range_pp": (range_obs * 100 if range_obs is not None else None),
            "attempt_range_restricted_hosts_pp": (
                range_restricted * 100 if range_restricted is not None else None
            ),
            "restricted": {
                "hosts": len(restricted_per_host),
                "per_attempt_n": restricted_n,
                "evaluable": restricted_evaluable,
                "homogeneity_p": homogeneity_p_restricted,
            },
            "restricted_hosts": n_restricted_hosts,
            "homogeneity_p": homogeneity_p,
        },
        "hosts": {
            "distinct": len(per_host),
            "with_clamped_retries": len(clamped_hosts),
            "top5_share_of_clamped": None,
        },
        "descriptive_503": {
            "retry_records": n503,
            "header_fraction": (header503 / n503 if n503 else None),
            "requested_ms": {
                "p50": pctile_of(requested503, 0.50),
                "p90": pctile_of(requested503, 0.90),
                "p99": pctile_of(requested503, 0.99),
                "max": (max(requested503) if requested503 else None),
            },
        },
        "decisions": {
            "abandon_clamp": bool(abandon),
            "build_nothing": bool(build_nothing),
            "pr1c_triggered": pr1c_triggered,
            "pr1c_state": pr1c_state,
            "verdict": verdict,
            "insufficient_evidence": insufficient,
        },
    }
    # Top-5 host share of clamped retries (owner per-host diagnostic).
    if total[SLOT_429_CLAMPED] > 0:
        per_host_clamped = sorted(
            (row[SLOT_429_CLAMPED] for row in per_host.values()), reverse=True
        )
        result["hosts"]["top5_share_of_clamped"] = sum(per_host_clamped[:5]) / total[
            SLOT_429_CLAMPED
        ]

    text = json.dumps(result, indent=2, sort_keys=True)
    if args.out:
        with open(args.out, "w", encoding="utf-8") as fh:
            fh.write(text + "\n")
    else:
        print(text)
    return 0


if __name__ == "__main__":
    sys.exit(main())
