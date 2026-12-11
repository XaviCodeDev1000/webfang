#!/usr/bin/env python3
"""Guard parity (#3323): every guard CI runs in a mirrored job, locally too.

The local gate mirrors `gate.needs` job by job (see
`scripts/ci_fast_gate_coverage.tsv`), but until this checker nothing
compared the individual guards inside those jobs with what
`scripts/ci_fast_gate.sh` actually invokes — so a guard added to CI
surfaced locally only as a failed CI round after push. This checker
fails in exactly that case.

Scope: jobs the TSV declares a lane for (`full-lanes` or `partial-lanes`
not `-`). Jobs declared never-local (`artifact-guards`, `obscura-hybrid`,
`coverage`) are out of scope by that same declaration. For every
`scripts/*.sh` token a scoped job's ci.yml block invokes, the gate must
either invoke it too or the script must appear in EXCEPTIONS below with
its reason. Stale exceptions (no longer in CI, or now wired locally)
fail as well, so the table cannot rot: wiring a guard locally forces
deleting its exception in the same change.

Env overrides (used by the structure harness's mutation self-test):
GUARD_PARITY_YML, GUARD_PARITY_TSV, GUARD_PARITY_GATE.
"""

import os
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
YML = Path(os.environ.get("GUARD_PARITY_YML", ROOT / ".github/workflows/ci.yml"))
TSV = Path(os.environ.get("GUARD_PARITY_TSV", ROOT / "scripts/ci_fast_gate_coverage.tsv"))
GATE = Path(os.environ.get("GUARD_PARITY_GATE", ROOT / "scripts/ci_fast_gate.sh"))

# script -> why CI runs it but the local gate does not. Grouped by reason;
# every entry must stay true (the checker fails stale entries).
EXCEPTIONS = {
    # Security lane: the TSV declares cargo audit/deny never run locally —
    # both guards are cargo-audit-backed and would fetch the advisory DB.
    "check_advisory_policy.sh": "security lane: cargo-audit-backed; TSV declares audit never runs locally",
    "test_advisory_policy.sh": "security lane: cargo-audit-backed harness (see check_advisory_policy.sh)",
    "check_no_dead_ignores.sh": "security lane: runs cargo audit without the ignore list; TSV declares audit never runs locally",
    "test_no_dead_ignores.sh": "security lane: cargo-audit-backed harness (see check_no_dead_ignores.sh)",
    # Declared in the TSV repo-guards note itself: runs in ci.yml only.
    "split_tests.sh": "TSV repo-guards note: split-tests tool smoke runs in ci.yml only",
    # Release-flow machinery: path-gated release jobs, not crawl guards.
    "apply_release_pins.sh": "release-flow machinery, path-gated in CI",
    "bump_docs_version_pins.sh": "release-flow machinery, path-gated in CI",
    "check_release_plz_token_free_update.sh": "release-flow machinery (release-plz pin audit), path-gated in CI",
    "test_bump_support_patch.sh": "release-flow harness (support-line bump), path-gated in CI",
    "test_cut_support_branch.sh": "release-flow harness (support branch cut), path-gated in CI",
    "test_rotate_stable.sh": "release-flow harness (stable rotation), path-gated in CI",
    "test_seed_publish_atomicity.sh": "release-flow harness (seed publish), path-gated in CI",
    "test_seed_recipe_coherence.sh": "release-flow harness (seed recipe), path-gated in CI",
    "test_seed_target_refusal.sh": "release-flow harness (seed target refusal), path-gated in CI",
    "test_release_plz_coherence.sh": "release-flow harness (release-plz coherence), path-gated in CI",
    # Harness-of-a-local-guard: the check runs locally; its semantics
    # harness runs only in CI (the TSV repo-guards partiality declaration).
    "test_ai_providers_doc.sh": "harness of check_ai_providers_doc.sh, which runs locally",
    "test_data_flow_doc.sh": "harness of check_data_flow_doc.sh, which runs locally",
    "test_dead_tests.sh": "harness of check_dead_tests.sh, which runs locally",
    "test_dependency_direction.sh": "harness of check_dependency_direction.sh, which runs locally",
    "test_duplication.sh": "harness of check_duplication.sh, which runs locally",
    "test_intra_crate_allowlist.sh": "harness of the direction allowlist, whose gate runs locally",
    "test_intra_crate_direction.sh": "harness of check_intra_crate_direction.sh, which runs locally",
    "test_mcp_public_surface.sh": "harness of check_mcp_public_surface.sh, which runs locally",
    "test_refresh_real_tree_golden.sh": "harness of the golden writer; the lint tool's own tests run locally",
    "test_release_dispatch_gate.sh": "harness of check_release_dispatch.sh, which runs locally",
    "test_release_feature_matrix.sh": "harness of check_release_feature_matrix.sh, which runs locally",
    "test_target_isolation_envrc.sh": "harness of check_target_isolation.sh, which runs locally",
    # Heavyweight or specialised: measured too slow or too broad for every
    # local gate run; CI lanes own them.
    "test_guard_coverage.sh": "heavyweight (>120s measured locally); CI repo-guards owns it",
    "test_build_graph.sh": "build-graph lot harness (graph-shape pins, CI-only)",
    "test_archive_reproducibility.sh": "release archive artifact harness (published artifact, CI-only)",
    "test_breaking_surface.sh": "pr-validation workflow guard; shared matrix runs locally via test_merge_when_green_breaking.sh",
    # Merge-queue semantics: siblings run locally; these two pin queue-only
    # behaviour in the CI merge group.
    "test_merge_when_green_merged_state.sh": "merge-queue semantics harness; sibling harnesses run locally",
    "test_merge_when_green_queue.sh": "merge-queue semantics harness; sibling harnesses run locally",
    # The gate's own self-test runs in CI; locally the structure harness
    # (which this checker feeds) is the runnable half.
    "test_ci_fast_gate.sh": "fast-gate self-test; the structure harness runs locally instead",
    # PR-context only: merge_group ref semantics exist only in CI events.
    "test_pr_validation_merge_group_ref.sh": "pr-validation merge_group context, CI-only by construction",
}

SCRIPT_RE = re.compile(r"scripts/([A-Za-z0-9_.-]+\.sh)")
JOB_RE = re.compile(r"^  ([A-Za-z0-9_-]+):\s*$")


def scoped_jobs() -> set[str]:
    jobs = set()
    for line in TSV.read_text().splitlines():
        if not line.strip() or line.startswith("#"):
            continue
        fields = line.split("\t")
        if len(fields) < 3:
            continue
        if fields[1] != "-" or fields[2] != "-":
            jobs.add(fields[0])
    return jobs


def job_scripts() -> dict[str, set[str]]:
    jobs: dict[str, set[str]] = {}
    current = None
    in_jobs = False
    for line in YML.read_text().splitlines():
        if line.startswith("jobs:"):
            in_jobs = True
            continue
        if in_jobs and line and not line[0].isspace():
            in_jobs = False
        if not in_jobs:
            continue
        m = JOB_RE.match(line)
        if m:
            current = m.group(1)
            jobs.setdefault(current, set())
            continue
        if current:
            jobs[current].update(SCRIPT_RE.findall(line))
    return jobs


def main() -> int:
    scoped = scoped_jobs()
    per_job = job_scripts()
    gate = set(SCRIPT_RE.findall(GATE.read_text()))

    universe: dict[str, set[str]] = {}
    for job in scoped:
        for script in per_job.get(job, set()):
            universe.setdefault(script, set()).add(job)

    failures = 0
    missing = sorted(set(universe) - gate - set(EXCEPTIONS))
    if missing:
        failures += 1
        print("FAIL: CI guards with no local mirror and no named exception:")
        for script in missing:
            print(f"  {script}  (CI jobs: {', '.join(sorted(universe[script]))})")
        print("  Wire each into scripts/ci_fast_gate.sh, or except it in")
        print("  scripts/check_guard_parity.py with its reason.")

    stale = sorted(
        s for s in EXCEPTIONS if s not in universe or s in gate
    )
    if stale:
        failures += 1
        print("FAIL: stale parity exceptions (not in CI, or now wired locally):")
        for script in stale:
            why = "now wired locally" if script in gate else "no longer invoked by a scoped CI job"
            print(f"  {script}: {why} — {EXCEPTIONS[script]}; remove the entry")

    if failures:
        return 1
    print(
        f"OK: guard parity — {len(universe)} CI scripts across {len(scoped)} "
        f"mirrored jobs; {len(gate & set(universe))} run locally, "
        f"{len(EXCEPTIONS)} excepted by name"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
