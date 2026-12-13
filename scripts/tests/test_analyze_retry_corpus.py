"""Stdlib unittest suite for `scripts/analyze_retry_corpus.py` (#3313 step 2).

Run from the repository root:

    python3 -m unittest discover -s scripts/tests -p 'test_analyze_retry_corpus.py'

Covers only the script's own contract (exit codes, determinism, evidence
gates, unjoinable-record accounting) — the statistical rules themselves
are pre-registered on issue #3313 and exercised externally by the
synthetic-corpus controls and coverage simulation.
"""

import contextlib
import importlib.util
import io
import json
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "analyze_retry_corpus.py"
_spec = importlib.util.spec_from_file_location("analyze_retry_corpus", SCRIPT)
mod = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(mod)

MSG_RETRY = "retrying after HTTP status"
MSG_TRANSPORT = "transport failure fetching URL — retrying"
MSG_OUTCOME = "attempt outcome"


def _line(span_id, message, fields):
    return {
        "timestamp": "2026-12-12T00:00:00.000000Z",
        "level": "INFO",
        "target": "webfang_core::infrastructure::downloader::wreq_downloader::retry",
        "span": "fetch_inner",
        "span_id": f"{span_id:016x}",
        "trace_id": "0123456789abcdef",
        "message": message,
        "fields": fields,
    }


def _retry(span_id, host, attempt=0, clamped=True):
    fields = {
        "url": f"https://{host}/p",
        "host": host,
        "attempt": attempt,
        "max_retries": 3,
        "status": 429,
        "delay_ms": 10000,
        "clamped": clamped,
    }
    if clamped:
        fields.update(
            {"retry_after_case": "delta_seconds", "requested_ms": 3600000, "honored_ms": 10000}
        )
    return _line(span_id, MSG_RETRY, fields)


def _outcome(span_id, host, attempt=1, outcome="success", status=200):
    fields = {"url": f"https://{host}/p", "host": host, "attempt": attempt, "outcome": outcome}
    if status is not None:
        fields["status"] = status
    return _line(span_id, MSG_OUTCOME, fields)


def _mixed_corpus():
    lines = []
    # 6 resolved clamped retries: 4 succeed on the next attempt, 2 retry again.
    for i in range(6):
        host = f"h{i % 2}.example.test"
        lines.append(_retry(i + 1, host))
        if i < 4:
            lines.append(_outcome(i + 1, host))
        else:
            lines.append(_retry(i + 1, host, attempt=1, clamped=False))
            lines.append(_outcome(i + 1, host, attempt=2, outcome="retries_exhausted", status=429))
    # 2 transport retries that recover.
    for j in range(2):
        sid = 100 + j
        host = "h0.example.test"
        lines.append(
            _line(
                sid,
                MSG_TRANSPORT,
                {"url": f"https://{host}/p", "host": host, "attempt": 0,
                 "max_retries": 3, "error": "tcp connect error", "delay_ms": 1000},
            )
        )
        lines.append(_outcome(sid, host, attempt=1))
    return lines


class AnalyzeRetryCorpusTests(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.dir = Path(self._tmp.name)

    def _write(self, name, lines):
        path = self.dir / name
        path.write_text("".join(json.dumps(x) + "\n" for x in lines), encoding="utf-8")
        return str(path)

    def _run(self, path, *extra):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = mod.main([path, "--bootstraps", "200", *extra])
        return code, out.getvalue(), err.getvalue()

    def test_empty_input_exits_2(self):
        path = self._write("empty.jsonl", [])
        code, _out, err = self._run(path)
        self.assertEqual(code, 2)
        self.assertIn("no classified ladder records", err)

    def test_deterministic_output(self):
        path = self._write("mixed.jsonl", _mixed_corpus())
        code1, out1, _ = self._run(path)
        code2, out2, _ = self._run(path)
        self.assertEqual(code1, 0)
        self.assertEqual(code2, 0)
        self.assertEqual(out1, out2, "same input + fixed seed must be byte-identical")
        json.loads(out1)  # parses

    def test_insufficient_evidence_flagged(self):
        path = self._write("small.jsonl", _mixed_corpus())
        code, out, _ = self._run(path)
        self.assertEqual(code, 0)
        result = json.loads(out)
        self.assertTrue(result["decisions"]["insufficient_evidence"])
        self.assertEqual(result["decisions"]["verdict"], "inconclusive")
        self.assertFalse(result["decisions"]["abandon_clamp"])
        self.assertFalse(result["decisions"]["build_nothing"])

    def test_unjoinable_clamped_retries_counted_and_excluded(self):
        lines = []
        # 2 resolved clamped retries, both succeed on the next attempt.
        for i in range(2):
            lines.append(_retry(i + 1, "h0.example.test"))
            lines.append(_outcome(i + 1, "h0.example.test"))
        # 3 clamped retries whose span ends right after the retry record.
        for j in range(3):
            lines.append(_retry(50 + j, "h1.example.test"))
        path = self._write("unjoinable.jsonl", lines)
        code, out, _ = self._run(path)
        self.assertEqual(code, 0)
        result = json.loads(out)
        metrics = result["metrics_429"]
        self.assertEqual(metrics["clamped_resolved"], 2)
        self.assertEqual(metrics["clamped_unresolved"], 3)
        self.assertEqual(metrics["clamped_success"]["point"], 1.0)
        self.assertEqual(result["inputs"]["unjoinable_retry_records"], 3)


    def _retry429(self, lines, sid, host, attempt, header):
        fields = {
            "url": f"https://{host}/p",
            "host": host,
            "attempt": attempt,
            "max_retries": 3,
            "status": 429,
            "delay_ms": 1000,
            "clamped": False,
        }
        if header:
            fields.update(
                {"retry_after_case": "delta_seconds", "requested_ms": 5000, "honored_ms": 5000}
            )
        else:
            fields["retry_after_case"] = "absent"
        lines.append(_line(sid, MSG_RETRY, fields))

    def test_pr1c_positive_control_real_attempt_effect_triggers(self):
        import random

        rng = random.Random(11)
        hosts = [f"h{i:02d}.example.test" for i in range(30)]
        probs = [0.30, 0.30, 0.75]
        lines = []
        for sid in range(1, 241):
            host = hosts[rng.randrange(30)]
            for attempt in range(3):
                self._retry429(lines, sid, host, attempt, rng.random() < probs[attempt])
            lines.append(_outcome(sid, host, attempt=3))
        path = self._write("control_positive.jsonl", lines)
        code, out, _ = self._run(path)
        self.assertEqual(code, 0)
        result = json.loads(out)
        metrics = result["metrics_429"]
        self.assertGreater(metrics["attempt_range_pp"], 10)
        self.assertLess(metrics["homogeneity_p"], 0.01)
        self.assertTrue(result["decisions"]["pr1c_triggered"])
        self.assertEqual(result["decisions"]["pr1c_state"], "triggered")

    def test_pr1c_host_mix_spread_does_not_trigger(self):
        import random

        rng = random.Random(12)
        hosts_a = [f"a{i:02d}.example.test" for i in range(15)]
        hosts_b = [f"b{i:02d}.example.test" for i in range(15)]
        lines = []
        sid = 0
        for host in hosts_a * 16:  # 240 spans, attempts 0-1 only, header p=0.9
            sid += 1
            for attempt in range(2):
                self._retry429(lines, sid, host, attempt, rng.random() < 0.9)
            lines.append(_outcome(sid, host, attempt=2))
        for host in hosts_b * 16:  # 240 spans, attempts 0-2, header p=0.1
            sid += 1
            for attempt in range(3):
                self._retry429(lines, sid, host, attempt, rng.random() < 0.1)
            lines.append(_outcome(sid, host, attempt=3))
        path = self._write("control_mix.jsonl", lines)
        code, out, _ = self._run(path)
        self.assertEqual(code, 0)
        result = json.loads(out)
        metrics = result["metrics_429"]
        self.assertGreater(metrics["attempt_range_pp"], 10, "aggregate spread exists (host mix)")
        self.assertLessEqual(
            metrics["attempt_range_restricted_hosts_pp"], 10, "vanishes within hosts at all attempts"
        )
        self.assertFalse(result["decisions"]["pr1c_triggered"])


    def test_pr1c_small_restricted_is_not_evaluable(self):
        # 5 common hosts present at every attempt (250 retries/attempt
        # within the restricted set) but below the 20-host floor: the
        # diagnostic must be not_evaluable, never not_triggered.
        lines = []
        sid = 0
        for hi in range(5):
            host = f"c{hi}.example.test"
            for _ in range(50):
                sid += 1
                for attempt in range(3):
                    self._retry429(lines, sid, host, attempt, attempt == 2)
                lines.append(_outcome(sid, host, attempt=3))
        path = self._write("small_restricted.jsonl", lines)
        code, out, _ = self._run(path)
        self.assertEqual(code, 0)
        result = json.loads(out)
        self.assertEqual(result["decisions"]["pr1c_state"], "not_evaluable")
        self.assertFalse(result["decisions"]["pr1c_triggered"])
        self.assertLess(result["metrics_429"]["restricted"]["hosts"], 20)

    def test_pr1c_host_mix_five_common_hosts_is_not_evaluable(self):
        # Aggregate spread >10pp driven only by host mix; the 5 common
        # hosts are flat across attempts. Below the floor the state must
        # be not_evaluable — explicitly NOT "not_triggered", which would
        # absolve the last-attempt bias.
        lines = []
        sid = 0
        for hi in range(20):
            host = f"x{hi:02d}.example.test"
            for _ in range(12):
                sid += 1
                for attempt in range(2):
                    self._retry429(lines, sid, host, attempt, True)
                lines.append(_outcome(sid, host, attempt=2))
        for hi in range(20):
            host = f"y{hi:02d}.example.test"
            for _ in range(12):
                sid += 1
                self._retry429(lines, sid, host, 0, False)
                lines.append(_outcome(sid, host, attempt=1))
        for hi in range(5):
            host = f"c{hi}.example.test"
            for _ in range(40):
                sid += 1
                for attempt in range(3):
                    self._retry429(lines, sid, host, attempt, attempt == 1)
                lines.append(_outcome(sid, host, attempt=3))
        path = self._write("mix_small.jsonl", lines)
        code, out, _ = self._run(path)
        self.assertEqual(code, 0)
        result = json.loads(out)
        self.assertGreater(result["metrics_429"]["attempt_range_pp"], 10)
        self.assertEqual(result["decisions"]["pr1c_state"], "not_evaluable")
        self.assertFalse(result["decisions"]["pr1c_triggered"])


    def _run_paths(self, paths):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = mod.main([*paths, "--bootstraps", "200"])
        return code, out.getvalue(), err.getvalue()

    def test_same_span_ids_in_two_files_are_distinct_spans(self):
        # Both files reuse (trace_id, span_id) = the fixed helper values:
        # trace/span ids are per-process counters in real traces, so a
        # multi-file run must qualify the join by source file. Merged,
        # file A's clamped retry would resolve against file B's retry
        # (not-success) and the spans would collapse into one.
        a = self._write(
            "a.jsonl",
            [_retry(1, "ha.example.test"), _outcome(1, "ha.example.test")],
        )
        b = self._write(
            "b.jsonl",
            [
                _retry(1, "hb.example.test"),
                _retry(1, "hb.example.test", attempt=1, clamped=False),
                _outcome(1, "hb.example.test", attempt=2, outcome="retries_exhausted", status=429),
            ],
        )
        code, out, _ = self._run_paths([a, b])
        self.assertEqual(code, 0)
        result = json.loads(out)
        self.assertEqual(result["inputs"]["spans"], 2)
        self.assertEqual(result["metrics_429"]["clamped_resolved"], 2)
        self.assertEqual(result["metrics_429"]["clamped_success"]["point"], 0.5)
        self.assertEqual(result["inputs"]["unjoinable_retry_records"], 0)

    def test_truncated_span_does_not_join_across_files(self):
        # File A ends mid-span (clamped retry, no following event); file B
        # reuses the same span id with a complete span. The truncated
        # residual must land in A's own unjoinable/unresolved accounting,
        # never resolve against B's first event.
        a = self._write("truncated.jsonl", [_retry(1, "ha.example.test")])
        b = self._write(
            "complete.jsonl",
            [_retry(1, "hb.example.test"), _outcome(1, "hb.example.test")],
        )
        code, out, _ = self._run_paths([a, b])
        self.assertEqual(code, 0)
        result = json.loads(out)
        self.assertEqual(result["inputs"]["spans"], 2)
        self.assertEqual(result["metrics_429"]["clamped_unresolved"], 1)
        self.assertEqual(result["inputs"]["unjoinable_retry_records"], 1)
        self.assertEqual(result["metrics_429"]["clamped_resolved"], 1)
        self.assertEqual(result["metrics_429"]["clamped_success"]["point"], 1.0)

    def test_output_invariant_to_file_renaming(self):
        # Renaming the inputs (inverting their sorted order) must not move
        # any metric: bootstrap clusters are drawn in host-name order, not
        # in first-appearance order. inputs.files legitimately differs
        # (it echoes the basenames), so it is excluded from the comparison.
        lines = [_retry(1, "ha.example.test"), _outcome(1, "ha.example.test")]
        other = self.dir / "renamed"
        other.mkdir()
        a = self._write("a.jsonl", lines)
        code1, out1, _ = self._run(a)
        # second run reads the same bytes under the opposite sorted name
        renamed = other / "z.jsonl"
        renamed.write_text(Path(a).read_text(encoding="utf-8"), encoding="utf-8")
        code2, out2, _ = self._run(str(renamed))
        self.assertEqual(code1, 0)
        self.assertEqual(code2, 0)
        r1, r2 = json.loads(out1), json.loads(out2)
        r1["inputs"].pop("files")
        r2["inputs"].pop("files")
        self.assertEqual(r1, r2)

    def test_output_independent_of_argument_order(self):
        a = self._write(
            "a.jsonl",
            [_retry(1, "ha.example.test"), _outcome(1, "ha.example.test")],
        )
        b = self._write(
            "b.jsonl",
            [
                _retry(1, "hb.example.test"),
                _retry(1, "hb.example.test", attempt=1, clamped=False),
                _outcome(1, "hb.example.test", attempt=2, outcome="retries_exhausted", status=429),
            ],
        )
        code1, out1, _ = self._run_paths([a, b])
        code2, out2, _ = self._run_paths([b, a])
        self.assertEqual(code1, 0)
        self.assertEqual(code2, 0)
        self.assertEqual(out1, out2, "argument order must not change the output")

    def test_coverage_and_cost_known_truth(self):
        # Six spans, hand-counted:
        #  s1 first-attempt success (one outcome record, no retry)
        #  s2 clamped retry (10s) then success, 12s span duration
        #  s3 clamped retry (10s), retry (1s), retries_exhausted
        #  s4 transport retry (1s) then success
        #  s5 clamped retry then cancelled (excluded everywhere)
        #  s6 clamped retry only (truncated: no terminal outcome)
        host = "h.example.test"
        second = _retry(3, host, attempt=1, clamped=False)
        second["fields"]["delay_ms"] = 1000
        lines = [
            _outcome(1, host, attempt=0),
            _retry(2, host),
            _outcome(2, host),
            _retry(3, host),
            second,
            _outcome(3, host, attempt=2, outcome="retries_exhausted", status=429),
            _line(4, MSG_TRANSPORT, {"url": f"https://{host}/p", "host": host,
                                     "attempt": 0, "delay_ms": 1000}),
            _outcome(4, host),
            _retry(5, host),
            _outcome(5, host, outcome="cancelled", status=None),
            _retry(6, host),
        ]
        lines[2]["timestamp"] = "2026-12-12T00:00:12.000000Z"
        path = self._write("coverage.jsonl", lines)
        code, out, _ = self._run(path)
        self.assertEqual(code, 0)
        cc = json.loads(out)["coverage_and_cost"]
        self.assertEqual(cc["urls_with_outcome"], 4)
        self.assertEqual(cc["urls_2xx"], 3)
        self.assertEqual(cc["coverage"], 0.75)
        self.assertEqual(cc["cancelled_excluded"], 1)
        self.assertEqual(cc["total_delay_ms"], 32000)
        self.assertEqual(cc["delay_ms_missing_records"], 0)
        self.assertEqual(cc["retry_records_without_eventual_success"], 2)
        self.assertEqual(cc["counterfactual_mark_rate_limited"],
                         {"urls_lost": 1, "retry_attempts_saved": 4,
                          "time_saved_ms": 31000, "coverage": 0.5})
        self.assertEqual(cc["spans_with_duration"], 5)
        self.assertEqual(cc["span_duration_ms"]["max"], 12000)
        self.assertEqual(cc["span_duration_ms"]["p50"], 0)

    def test_coverage_and_cost_on_mixed_corpus(self):
        # _mixed_corpus: 4 clamped-then-success, 2 clamped-then-exhausted
        # (2 retries each), 2 transport-then-success. Hand-counted:
        # urls_with_outcome=8, urls_2xx=6, total delay 82s of retries,
        # retry records without eventual success=4, counterfactual
        # lost=4, attempts saved=8 (4 success spans x1 + 2 exhausted
        # spans x2), time saved=80s, coverage (6-4)/8=0.25.
        path = self._write("mixed.jsonl", _mixed_corpus())
        code, out, _ = self._run(path)
        self.assertEqual(code, 0)
        result = json.loads(out)
        self.assertEqual(
            set(result),
            {"parameters", "inputs", "metrics_429", "hosts", "descriptive_503",
             "decisions", "coverage_and_cost"},
        )
        cc = result["coverage_and_cost"]
        self.assertEqual(cc["urls_with_outcome"], 8)
        self.assertEqual(cc["urls_2xx"], 6)
        self.assertEqual(cc["coverage"], 0.75)
        self.assertEqual(cc["cancelled_excluded"], 0)
        self.assertEqual(cc["total_delay_ms"], 82000)
        self.assertEqual(cc["retry_records_without_eventual_success"], 4)
        self.assertEqual(cc["counterfactual_mark_rate_limited"],
                         {"urls_lost": 4, "retry_attempts_saved": 8,
                          "time_saved_ms": 80000, "coverage": 0.25})

    def test_counterfactual_policy_cases(self):
        # Hand-built policy cases for "do not retry after a clamped 429"
        # (requested over ceiling). The policy stops at the FIRST clamped
        # 429: every retry from there on is saved, and the URL is lost
        # only if the span would still have ended in success.
        #  (a) clamped(10s) -> success:            lost 1, saved 1 att / 10000ms
        #  (b) clamped(10s) -> retry(1s) -> ok:    lost 1, saved 2 att / 11000ms
        #  (c) clamped(10s) -> exhausted:          lost 0, saved 1 att / 10000ms
        #  (d) clamped(10s) -> retry(1s) -> fail:  lost 0, saved 2 att / 11000ms
        #  (e) 429 under ceiling (honoured 5s requested, delay 1000)
        #      -> success: policy does not trigger, contributes nothing
        host = "h.example.test"
        under = _retry(5, host, attempt=0, clamped=False)
        under["fields"].update({"delay_ms": 1000, "retry_after_case": "delta_seconds",
                                "requested_ms": 5000, "honored_ms": 5000})
        retry_b = _retry(2, host, attempt=1, clamped=False)
        retry_b["fields"]["delay_ms"] = 1000
        retry_d = _retry(4, host, attempt=1, clamped=False)
        retry_d["fields"]["delay_ms"] = 1000
        lines = [
            _retry(1, host), _outcome(1, host),
            _retry(2, host), retry_b, _outcome(2, host),
            _retry(3, host), _outcome(3, host, outcome="retries_exhausted", status=429),
            _retry(4, host), retry_d,
            _outcome(4, host, attempt=2, outcome="retries_exhausted", status=429),
            under, _outcome(5, host),
        ]
        path = self._write("policy.jsonl", lines)
        code, out, _ = self._run(path)
        self.assertEqual(code, 0)
        cc = json.loads(out)["coverage_and_cost"]
        self.assertEqual(cc["urls_with_outcome"], 5)
        self.assertEqual(cc["urls_2xx"], 3)
        self.assertEqual(cc["retry_records_without_eventual_success"], 3)
        self.assertEqual(cc["counterfactual_mark_rate_limited"],
                         {"urls_lost": 2, "retry_attempts_saved": 6,
                          "time_saved_ms": 42000, "coverage": 0.2})


if __name__ == "__main__":
    unittest.main()
