#!/usr/bin/env python3
"""Coverage and cost aggregates for the #3313 step-2 measurement run.

Additive companion to `analyze_retry_corpus.py`: every existing section of
its output (parameters, inputs, metrics_429, hosts, descriptive_503,
decisions) is computed exactly as before; this module only fills the new
top-level `coverage_and_cost` key from the same classified spans. No
threshold, seed, bootstrap count, statistical rule or verdict label lives
here or is changed by it.

Definitions (fixed for the run, mirroring the analyzer's docstring):

- A span's terminal outcome is its last classified event when that event is
  an `outcome` record. `urls_with_outcome` counts spans that have one.
- `urls_2xx` counts spans whose terminal outcome is `success`. By the
  PR-1a classification contract, `success` is the 2xx outcome, so this is
  the trace-visible form of "URL ended in 2xx" — including URLs that
  succeeded on the first attempt, which leave exactly one `attempt
  outcome` record and no retry record.
- `coverage` is `urls_2xx / urls_with_outcome` (null when the denominator
  is zero). Spans without a terminal outcome (truncated traces) are in
  neither side; fetches that emit no classified event at all (entry
  already cancelled, by design) are invisible to this section, exactly as
  they are to every other section.
- `total_delay_ms` sums `delay_ms` over status-retry and transport-retry
  records in non-cancelled spans. A retry record without a numeric
  `delay_ms` contributes 0 and is counted in `delay_ms_missing_records`.
- `span_duration_ms` summarises, per non-cancelled span with at least one
  timestamped classified event, last-minus-first event timestamps
  (epoch milliseconds). Percentiles are nearest-rank, like the 503
  `requested_ms` summary.
- `retry_records_without_eventual_success` counts retry records (status
  and transport) in non-cancelled spans whose terminal outcome is known
  and is not `success`. These are attempt records, not wire dials:
  redirects are resolved inside the HTTP client and never reach the
  trace, so one attempt can be several dials. The pre-registration's
  "wasted requests counted in dials" cannot be computed exactly from
  `--trace-file` output; this field is the trace-visible lower bound,
  declared as a limitation everywhere it is reported.
- Counterfactual "mark rate-limited without retrying", scoped to 429
  responses whose `requested_ms` exceeded the ceiling (the clamped 429
  records; a 429 at or below the ceiling is honoured and retried exactly
  as today, and non-429 outcomes are untouched): under that policy the
  crawl stops at the first clamped 429 of a span. `urls_lost` counts
  triggered spans that would still have ended in `success`;
  `retry_attempts_saved` counts every retry record from that first
  clamped 429 onward in triggered spans (success-ending or not, attempts
  that would never be made); `time_saved_ms` sums those records'
  `delay_ms` (sleeps that would never happen); `coverage` is the
  resulting coverage had those URLs been marked rate-limited there.
- Cancelled spans are excluded from every aggregate in this section and
  counted in `cancelled_excluded`, while #3467 is open: cancellation is a
  control signal, not a site failure, and must not enter failure (or
  coverage/cost) denominators.
"""

from datetime import datetime, timezone


def _percentile(sorted_values, q):
    if not sorted_values:
        return None
    idx = min(len(sorted_values) - 1, max(0, int(q * len(sorted_values))))
    return sorted_values[idx]


def coverage_and_cost(spans):
    urls_with_outcome = 0
    urls_2xx = 0
    cancelled_excluded = 0
    total_delay_ms = 0
    delay_ms_missing_records = 0
    durations = []
    retry_without_success = 0
    lost_urls = 0
    retry_attempts_saved = 0
    time_saved_ms = 0

    for events in spans:
        terminal = events[-1] if events and events[-1]["kind"] == "outcome" else None
        outcome_name = terminal["outcome"] if terminal is not None else None
        if outcome_name == "cancelled":
            cancelled_excluded += 1
            continue

        stamps = [ev["timestamp_ms"] for ev in events if ev.get("timestamp_ms") is not None]
        if stamps:
            durations.append(max(stamps) - min(stamps))

        span_retry_records = 0
        for i, ev in enumerate(events):
            if ev["kind"] in ("status_retry", "transport_retry"):
                span_retry_records += 1
                if ev.get("delay_ms") is not None:
                    total_delay_ms += ev["delay_ms"]
                else:
                    delay_ms_missing_records += 1
        trigger_idx = next(
            (
                i
                for i, ev in enumerate(events)
                if ev["kind"] == "status_retry"
                and ev.get("status") == 429
                and ev.get("clamped")
            ),
            None,
        )
        if trigger_idx is not None:
            saved = [
                ev
                for ev in events[trigger_idx:]
                if ev["kind"] in ("status_retry", "transport_retry")
            ]
            retry_attempts_saved += len(saved)
            time_saved_ms += sum(ev["delay_ms"] for ev in saved if ev.get("delay_ms") is not None)
            if outcome_name == "success":
                lost_urls += 1

        if terminal is not None:
            urls_with_outcome += 1
            if outcome_name == "success":
                urls_2xx += 1
            else:
                retry_without_success += span_retry_records

    durations.sort()
    return {
        "urls_with_outcome": urls_with_outcome,
        "urls_2xx": urls_2xx,
        "coverage": (urls_2xx / urls_with_outcome) if urls_with_outcome else None,
        "cancelled_excluded": cancelled_excluded,
        "total_delay_ms": total_delay_ms,
        "delay_ms_missing_records": delay_ms_missing_records,
        "span_duration_ms": {
            "p50": _percentile(durations, 0.50),
            "p90": _percentile(durations, 0.90),
            "p99": _percentile(durations, 0.99),
            "max": durations[-1] if durations else None,
        },
        "spans_with_duration": len(durations),
        "retry_records_without_eventual_success": retry_without_success,
        "counterfactual_mark_rate_limited": {
            "urls_lost": lost_urls,
            "retry_attempts_saved": retry_attempts_saved,
            "time_saved_ms": time_saved_ms,
            "coverage": (
                (urls_2xx - lost_urls) / urls_with_outcome if urls_with_outcome else None
            ),
        },
    }


def epoch_ms(value):
    """Parse an ISO-8601 trace timestamp to epoch milliseconds, or None."""
    if not isinstance(value, str) or not value:
        return None
    try:
        parsed = datetime.fromisoformat(value.replace("Z", "+00:00"))
    except ValueError:
        return None
    if parsed.tzinfo is None:
        parsed = parsed.replace(tzinfo=timezone.utc)
    return int(parsed.timestamp() * 1000)
