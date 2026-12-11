#!/usr/bin/env python3
"""Coverage / false-trigger / power simulation for the #3313 step-2 analysis.

Companion to `scripts/analyze_retry_corpus.py` (whose pre-registered
parameters — host-cluster bootstrap, B=10000, seed 20261211, decision rules —
are fixed and echoed in every analyzer output). This harness only
GENERATES corpora with known ground truth and calls the analyzer as a
subprocess with its defaults, so the numbers below measure the published
rule as implemented, not a reimplementation.

Generator seeds are distinct per corpus (--seed-base + index); the
analysis seed stays at the analyzer default. Nothing here is run against
a real corpus: these are synthetic JSONL files in the exact
`--trace-file` record shape.

Modes:

- coverage (default): null homogeneity with per-host header-probability
  effects (clustering). Truths: clamped-retry success 0.6, over-ceiling
  share 0.10. Reports empirical CI95 coverage for both and the PR-1c
  false-trigger rate.
- mix-null: aggregate spread caused only by host mix, with a SMALL
  restricted set (5 common hosts present at all attempts). Reports false
  triggers under the current rule (analyzer output) and under the
  proposed rule (also requiring the homogeneity p-value computed on the
  restricted host set alone to be < 0.01; computed here with the
  analyzer's own bootstrap on the restricted counters).
- mix-null-big: host-mix-only aggregate spread with a restricted set of
  exactly the evaluability floor (20 common hosts present at all
  attempts, per-host header propensity constant across attempts, volume
  differing by attempt group). Reports false triggers under the current
  (pre-(d)) conjunction recomputed from the analyzer output and under
  the final four-condition rule (the analyzer's own decision).
- mix-null-big: host-mix-only aggregate spread with a restricted set of
  exactly the evaluability floor (20 common hosts present at all
  attempts, per-host header propensity constant across attempts, volume
  differing by attempt group). Reports false triggers under the current
  (pre-(d)) conjunction recomputed from the analyzer output and under
  the final four-condition rule (the analyzer's own decision).
- power: real per-attempt effect (attempt-2 header probability raised by
  --effect-pp over attempts 0/1). Reports the trigger rate under the
  analyzer's current (final) rule.

Examples:

    python3 scripts/coverage_sim.py --mode coverage --hosts 20
    python3 scripts/coverage_sim.py --mode mix-null
    python3 scripts/coverage_sim.py --mode power --effect-pp 20
"""

import argparse
import importlib.util
import json
import math
import random
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ANALYZER = HERE / "analyze_retry_corpus.py"
_spec = importlib.util.spec_from_file_location("analyze_retry_corpus", ANALYZER)
mod = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(mod)

MSG_RETRY = "retrying after HTTP status"
MSG_OUTCOME = "attempt outcome"
TRUE_SUCCESS = 0.6
TRUE_OVERCEDIL = 0.10


def emit(lines, sid, message, level, fields):
    lines.append(json.dumps({
        "timestamp": "2026-12-12T00:00:00.000000Z", "level": level,
        "target": "webfang_core::infrastructure::downloader::wreq_downloader::retry",
        "span": "fetch_inner", "span_id": f"{sid:016x}",
        "trace_id": "0123456789abcdef", "message": message, "fields": fields,
    }))


def retry429(lines, sid, host, attempt, header, clamped=False):
    fields = {"url": f"https://{host}/p", "host": host, "attempt": attempt,
              "max_retries": 3, "status": 429, "clamped": clamped}
    if clamped:
        fields.update({"delay_ms": 10000, "retry_after_case": "delta_seconds",
                       "requested_ms": 3600000, "honored_ms": 10000})
    elif header:
        fields.update({"delay_ms": 1000, "retry_after_case": "delta_seconds",
                       "requested_ms": 5000, "honored_ms": 5000})
    else:
        fields.update({"delay_ms": 1000, "retry_after_case": "absent"})
    emit(lines, sid, MSG_RETRY, "WARN", fields)


def outcome(lines, sid, host, attempt, status, name):
    fields = {"url": f"https://{host}/p", "host": host, "attempt": attempt,
              "outcome": name}
    if status is not None:
        fields["status"] = status
    emit(lines, sid, MSG_OUTCOME, "INFO", fields)


def gen_coverage(rng, n_hosts, spans, true_success=TRUE_SUCCESS, clamp_given_header=0.2):
    """Null homogeneity; per-host header effect; clamped success prob
    `true_success`; P(clamped | header) = `clamp_given_header`, so the
    population over-ceiling share is E[host_p] * clamp_given_header
    (host_p is symmetric around 0.5, hence E = 0.5 * clamp_given_header).
    """
    host_p = [min(0.95, max(0.05, rng.gauss(0.5, 0.18))) for _ in range(n_hosts)]
    hosts = [f"h{i:02d}.example.test" for i in range(n_hosts)]
    lines = []
    for sid in range(1, spans + 1):
        hi = rng.randrange(n_hosts)
        host, hp = hosts[hi], host_p[hi]
        prev_clamped = False
        done = False
        for attempt in range(3):
            if attempt > 0 and prev_clamped and rng.random() < true_success:
                outcome(lines, sid, host, attempt, 200, "success")
                done = True
                break
            header = rng.random() < hp
            clamped = header and rng.random() < clamp_given_header
            retry429(lines, sid, host, attempt, header, clamped)
            prev_clamped = clamped
        if not done:
            if prev_clamped and rng.random() < true_success:
                outcome(lines, sid, host, 3, 200, "success")
            else:
                outcome(lines, sid, host, 3, 429, "retries_exhausted")
    return lines


def gen_mix_null(rng):
    """Host-mix-only aggregate spread; restricted set = 5 common hosts."""
    lines = []
    sid = 0
    # X hosts (20): header p=0.85, records at attempts 0-1 only.
    for rep in range(20):
        for hi in range(20):
            sid += 1
            host = f"x{hi:02d}.example.test"
            for attempt in range(2):
                retry429(lines, sid, host, attempt, rng.random() < 0.85)
            outcome(lines, sid, host, 2, 200, "success")
    # Y hosts (20): header p=0.15, records at attempt 0 only.
    for rep in range(20):
        for hi in range(20):
            sid += 1
            host = f"y{hi:02d}.example.test"
            retry429(lines, sid, host, 0, rng.random() < 0.15)
            outcome(lines, sid, host, 1, 200, "success")
    # C hosts (5, common): header p=0.5 at every attempt, records at 0-2.
    for rep in range(40):
        for hi in range(5):
            sid += 1
            host = f"c{hi}.example.test"
            for attempt in range(3):
                retry429(lines, sid, host, attempt, rng.random() < 0.5)
            outcome(lines, sid, host, 3, 200, "success")
    return lines


def gen_mix_big(rng):
    """Host-mix-only aggregate spread with a LARGE restricted set.

    G1 hosts (20, propensity ~N(0.65, 0.15) per host): spans reach
    attempts 0,1,2. G2 hosts (20, propensity ~N(0.35, 0.15)): spans
    reach attempts 0,1 only. Per-host propensity is constant across
    attempts (homogeneity null within every host), but attempt-2
    records come only from G1, so the aggregate fraction jumps at
    attempt 2 purely from composition. Restricted set = G1 (20 hosts,
    300 retries/attempt): evaluable by the floor (>=20 hosts, >=200).
    """
    lines = []
    sid = 0
    g1 = [min(0.95, max(0.05, rng.gauss(0.65, 0.15))) for _ in range(20)]
    g2 = [min(0.95, max(0.05, rng.gauss(0.35, 0.15))) for _ in range(20)]
    for hi in range(20):
        for _ in range(15):
            sid += 1
            host = f"g1-{hi:02d}.example.test"
            for attempt in range(3):
                retry429(lines, sid, host, attempt, rng.random() < g1[hi])
            outcome(lines, sid, host, 3, 200, "success")
    for hi in range(20):
        for _ in range(15):
            sid += 1
            host = f"g2-{hi:02d}.example.test"
            for attempt in range(2):
                retry429(lines, sid, host, attempt, rng.random() < g2[hi])
            outcome(lines, sid, host, 2, 200, "success")
    return lines


def gen_power(rng, effect_pp, spans=300, n_hosts=30):
    hosts = [f"h{i:02d}.example.test" for i in range(n_hosts)]
    dev = {h: min(0.2, max(-0.2, rng.gauss(0.0, 0.1))) for h in hosts}
    lines = []
    for sid in range(1, spans + 1):
        host = hosts[rng.randrange(n_hosts)]
        for attempt in range(3):
            p = 0.4 + (effect_pp / 100.0 if attempt == 2 else 0.0) + dev[host]
            retry429(lines, sid, host, attempt, rng.random() < min(0.98, max(0.02, p)))
        outcome(lines, sid, host, 3, 200, "success")
    return lines


def run_analyzer(lines, tmp_path):
    tmp_path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    out = subprocess.run([sys.executable, str(ANALYZER), str(tmp_path)],
                         capture_output=True, text=True, check=True)
    return json.loads(out.stdout)


def cp_upper_one_sided(x, n, level=0.95):
    """Clopper-Pearson one-sided upper bound by bisection on the binomial CDF."""
    if x >= n:
        return 1.0
    lo, hi = 0.0, 1.0
    for _ in range(80):
        mid = (lo + hi) / 2
        cdf = sum(
            math.comb(n, k) * (mid ** k) * ((1 - mid) ** (n - k)) for k in range(x + 1)
        )
        if cdf > 1 - level:
            lo = mid
        else:
            hi = mid
    return (lo + hi) / 2


def main():
    ap = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    ap.add_argument("--mode", choices=["coverage", "mix-null", "mix-null-big", "power"], default="coverage")
    ap.add_argument("--corpora", type=int, default=200)
    ap.add_argument("--hosts", type=int, default=30)
    ap.add_argument("--spans", type=int, default=600)
    ap.add_argument("--seed-base", type=int, default=10000)
    ap.add_argument("--effect-pp", type=float, default=20.0)
    ap.add_argument("--true-success", type=float, default=TRUE_SUCCESS)
    ap.add_argument("--clamp-given-header", type=float, default=0.2)
    ap.add_argument("--tmp", default="/tmp/opencode/sim-corpus.jsonl")
    args = ap.parse_args()
    tmp = Path(args.tmp)

    if args.mode == "coverage":
        true_overceil = 0.5 * args.clamp_given_header
        cov_s = cov_o = triggers = insufficient = 0
        w_s = w_o = 0.0
        for s in range(args.corpora):
            lines = gen_coverage(
                random.Random(args.seed_base + s), args.hosts, args.spans,
                args.true_success, args.clamp_given_header,
            )
            d = run_analyzer(lines, tmp)
            m = d["metrics_429"]
            lo, hi = m["clamped_success"]["ci95"]
            if lo is not None and lo <= args.true_success <= hi:
                cov_s += 1
            if lo is not None:
                w_s += hi - lo
            lo2, hi2 = m["overceiling_share"]["ci95"]
            if lo2 is not None and lo2 <= true_overceil <= hi2:
                cov_o += 1
            if lo2 is not None:
                w_o += hi2 - lo2
            triggers += 1 if d["decisions"]["pr1c_triggered"] else 0
            insufficient += 1 if d["decisions"]["insufficient_evidence"] else 0
        n = args.corpora
        print(f"mode=coverage hosts={args.hosts} corpora={n} spans={args.spans} "
              f"generator_seeds={args.seed_base}..{args.seed_base + n - 1} "
              f"analysis_seed={mod.SEED} bootstraps={mod.BOOTSTRAPS}")
        print(f"coverage clamped_success (true {args.true_success}): {cov_s}/{n} = {cov_s / n:.3f} mean_width={w_s / n:.4f}")
        print(f"coverage overceiling_share (true {true_overceil}): {cov_o}/{n} = {cov_o / n:.3f} mean_width={w_o / n:.4f}")
        print(f"PR-1c false triggers: {triggers}/{n} = {triggers / n:.3f} CP95-upper={cp_upper_one_sided(triggers, n):.4f}")
        print(f"insufficient_evidence flagged: {insufficient}/{n}")
        return 0

    if args.mode == "mix-null":
        # The analyzer now implements the final rule itself, so its
        # decision is the FINAL-rule outcome. The pre-(d) rule is
        # recomputed here from the reported aggregate fields for contrast.
        old_rule = final_rule = not_eval = 0
        restr_sizes = []
        for s in range(args.corpora):
            rng = random.Random(args.seed_base + s)
            lines = gen_mix_null(rng)
            d = run_analyzer(lines, tmp)
            dec = d["decisions"]
            m = d["metrics_429"]
            restr_sizes.append(m["restricted"]["hosts"])
            old_ok = bool(
                all(m["attempts"][str(a)]["n"] >= 200 for a in range(3))
                and m["attempt_range_pp"] is not None and m["attempt_range_pp"] > 10
                and m["homogeneity_p"] is not None and m["homogeneity_p"] < 0.01
                and m["attempt_range_restricted_hosts_pp"] is not None
                and m["attempt_range_restricted_hosts_pp"] > 10
            )
            old_rule += 1 if old_ok else 0
            final_rule += 1 if dec["pr1c_triggered"] else 0
            not_eval += 1 if dec.get("pr1c_state") == "not_evaluable" else 0
            if (s + 1) % 50 == 0:
                print(f"progress {s + 1}/{args.corpora}", flush=True)
        n = args.corpora
        print(f"mode=mix-null corpora={n} generator_seeds={args.seed_base}..{args.seed_base + n - 1} "
              f"analysis_seed={mod.SEED} bootstraps={mod.BOOTSTRAPS}")
        print(f"restricted host set size: min={min(restr_sizes)} max={max(restr_sizes)}")
        print(f"false triggers PRE-(d) rule (recomputed): {old_rule}/{n} = {old_rule / n:.3f} CP95-upper={cp_upper_one_sided(old_rule, n):.4f}")
        print(f"false triggers FINAL rule (analyzer): {final_rule}/{n} = {final_rule / n:.3f} CP95-upper={cp_upper_one_sided(final_rule, n):.4f}")
        print(f"not_evaluable corpora: {not_eval}/{n}")
        return 0

    if args.mode == "mix-null-big":
        old_rule = final_rule = not_eval = 0
        for s in range(args.corpora):
            lines = gen_mix_big(random.Random(args.seed_base + s))
            d = run_analyzer(lines, tmp)
            dec = d["decisions"]
            m = d["metrics_429"]
            old_ok = bool(
                all(m["attempts"][str(a)]["n"] >= 200 for a in range(3))
                and m["attempt_range_pp"] is not None and m["attempt_range_pp"] > 10
                and m["homogeneity_p"] is not None and m["homogeneity_p"] < 0.01
                and m["attempt_range_restricted_hosts_pp"] is not None
                and m["attempt_range_restricted_hosts_pp"] > 10
            )
            old_rule += 1 if old_ok else 0
            final_rule += 1 if dec["pr1c_triggered"] else 0
            not_eval += 1 if dec.get("pr1c_state") == "not_evaluable" else 0
            if (s + 1) % 50 == 0:
                print(f"progress {s + 1}/{args.corpora}", flush=True)
        n = args.corpora
        print(f"mode=mix-null-big corpora={n} generator_seeds={args.seed_base}..{args.seed_base + n - 1} "
              f"analysis_seed={mod.SEED} bootstraps={mod.BOOTSTRAPS}")
        print(f"false triggers PRE-(d) rule (recomputed): {old_rule}/{n} = {old_rule / n:.3f} CP95-upper={cp_upper_one_sided(old_rule, n):.4f}")
        print(f"false triggers FINAL rule (analyzer): {final_rule}/{n} = {final_rule / n:.3f} CP95-upper={cp_upper_one_sided(final_rule, n):.4f}")
        print(f"not_evaluable corpora: {not_eval}/{n}")
        return 0

    # power mode
    hits = 0
    for s in range(args.corpora):
        lines = gen_power(random.Random(args.seed_base + s), args.effect_pp)
        d = run_analyzer(lines, tmp)
        hits += 1 if d["decisions"]["pr1c_triggered"] else 0
    n = args.corpora
    print(f"mode=power effect_pp={args.effect_pp} corpora={n} generator_seeds={args.seed_base}..{args.seed_base + n - 1} "
          f"analysis_seed={mod.SEED} bootstraps={mod.BOOTSTRAPS}")
    print(f"trigger rate at {args.effect_pp}pp effect: {hits}/{n} = {hits / n:.3f}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
