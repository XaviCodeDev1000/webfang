#!/usr/bin/env bash
# sweep_orphan_codedb_indexes.sh — reclaim codedb indexes left behind by
# removed worktrees.
#
# codedb keeps one index per project under ~/.codedb/projects/<hash>/, outside
# the worktree, so `git worktree remove` never touches it. This sweep finds
# the leftovers: a `<hash>/project.txt` whose recorded project path no longer
# exists. Dry-run by default; deletion requires --execute AND the owner-set
# SWEEP_CONFIRM_TOKEN — a WebFang-local owner confirmation defined by these
# sweep scripts, not a codedb requirement — mirroring sweep_orphan_targets.sh.
#
# Safety invariants:
# - A directory without project.txt is never a candidate (it cannot be tied
#   to a path, so deleting it by guesswork could drop a live index).
# - A project path that still exists is never a candidate, even with --path.
# - Only direct children of the projects root are ever removed.
#
# Usage: scripts/sweep_orphan_codedb_indexes.sh [--path <abs-removed>]...
#        [--execute] [--root <dir>]

set -euo pipefail

MODE="dry-run"
ROOT="${CODEDB_PROJECTS_DIR:-$HOME/.codedb/projects}"
declare -a PATH_FILTERS=()

usage() {
    cat <<'EOF'
sweep_orphan_codedb_indexes.sh — reclaim codedb indexes of removed worktrees

Options:
  --path <abs-path>   only indexes recorded against this removed path
                      (repeatable); default: every orphan index
  --execute           actually delete candidates (requires the WebFang-local
                      SWEEP_CONFIRM_TOKEN owner confirmation)
  --root <dir>        codedb projects root (default: ~/.codedb/projects)
  -h, --help          this text
EOF
}

while [[ $# -gt 0 ]]; do
    case "$1" in
    --path)
        [[ $# -ge 2 ]] || { echo "error: --path requires a value" >&2; exit 2; }
        PATH_FILTERS+=("$2"); shift 2 ;;
    --execute) MODE="execute"; shift ;;
    --root)
        [[ $# -ge 2 ]] || { echo "error: --root requires a value" >&2; exit 2; }
        ROOT="$2"; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "error: unknown option: $1" >&2; exit 2 ;;
esac
done

if [[ "$MODE" == "execute" && -z "${SWEEP_CONFIRM_TOKEN:-}" ]]; then
    echo "error: --execute requires SWEEP_CONFIRM_TOKEN set by the owner" >&2
    exit 2
fi

if [[ ! -d "$ROOT" ]]; then
    echo "error: codedb projects root not found: $ROOT" >&2
    exit 2
fi

# Only ever enumerate direct children of the root.
shopt -s nullglob
ENTRIES=("$ROOT"/*)
shopt -u nullglob

scanned=0
candidates=0
candidate_bytes=0
skipped_live=0
skipped_no_project_txt=0
declare -a CANDIDATE_DIRS=()

matches_filter() {
    local recorded="$1" f
    if [[ ${#PATH_FILTERS[@]} -eq 0 ]]; then
        return 0
    fi
    for f in "${PATH_FILTERS[@]}"; do
        [[ "$recorded" == "$f" ]] && return 0
    done
    return 1
}

for dir in "${ENTRIES[@]}"; do
    [[ -d "$dir" ]] || continue
    scanned=$((scanned + 1))

    project_file="$dir/project.txt"
    if [[ ! -f "$project_file" ]]; then
        skipped_no_project_txt=$((skipped_no_project_txt + 1))
        continue
    fi

    recorded="$(cat "$project_file")"
    recorded="${recorded%%$'\n'*}"
    recorded="${recorded%$'\r'}"
    [[ -n "$recorded" ]] || continue

    matches_filter "$recorded" || continue

    if [[ -d "$recorded" ]]; then
        skipped_live=$((skipped_live + 1))
        continue
    fi

    size_bytes="$(du -sb "$dir" 2>/dev/null | cut -f1)"
    [[ "$size_bytes" =~ ^[0-9]+$ ]] || size_bytes=0
    candidates=$((candidates + 1))
    candidate_bytes=$((candidate_bytes + size_bytes))
    CANDIDATE_DIRS+=("$dir")
    printf 'candidate\t%s\t%s bytes\t%s\n' "$dir" "$size_bytes" "$recorded"
done

if [[ "$MODE" == "execute" ]]; then
    for dir in "${CANDIDATE_DIRS[@]}"; do
        rm -rf -- "$dir"
        printf 'deleted\t%s\n' "$dir"
    done
fi

printf 'mode=%s scanned=%s candidates=%s candidate_bytes=%s skipped_live=%s skipped_no_project_txt=%s\n' \
    "$MODE" "$scanned" "$candidates" "$candidate_bytes" "$skipped_live" "$skipped_no_project_txt"
