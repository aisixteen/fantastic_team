#!/bin/sh
# sh scripts/coverage.sh | sh scripts/coverage-check.sh [floor file] — the coverage gate (#147).
# Reads the table scripts/coverage.sh prints (stdin) and compares each crate's line coverage
# with its floor in scripts/coverage-floor.txt (or the file given). Fails on:
#   a crate below its floor, a crate whose run failed, a measured crate with no floor,
#   a floor whose crate is not in the table, or a table with no rows.
# Floors are raised by hand; this script never writes them.
# Exit 0: every crate is at or above its floor. Exit 1: the gate failed. Exit 2: usage.
set -u
ROOT=$(cd "$(dirname "$0")/.." && pwd)
LC_ALL=C
export LC_ALL

case "${1:-}" in
  -h | --help) echo "usage: sh scripts/coverage.sh | sh scripts/coverage-check.sh [floor file]" >&2; exit 0 ;;
esac
[ $# -le 1 ] || { echo "usage: sh scripts/coverage.sh | sh scripts/coverage-check.sh [floor file]" >&2; exit 2; }
FLOOR=${1:-$ROOT/scripts/coverage-floor.txt}
[ -f "$FLOOR" ] || { echo "coverage-check: no floor file at $FLOOR" >&2; exit 2; }

# The floor file and the table, one awk: the floor file first (FNR == NR), then stdin.
awk '
  FNR == NR {
    if ($0 ~ /^[[:space:]]*(#|$)/) next
    if (NF != 2 || $2 !~ /^[0-9]+(\.[0-9]+)?$/) { printf "coverage-check: bad floor line %d: %s\n", FNR, $0; bad = 1; next }
    floor[$1] = $2 + 0; order[++n] = $1
    next
  }
  # a table row: | crate | line coverage | branch coverage |
  /^\|/ {
    split($0, cell, "|")
    crate = cell[2]; line = cell[3]
    gsub(/^[[:space:]]+|[[:space:]]+$/, "", crate)
    gsub(/^[[:space:]]+|[[:space:]]+$/, "", line)
    if (crate == "crate" || crate ~ /^-+$/) next
    rows++
    seen[crate] = 1
    if (!(crate in floor)) { printf "coverage-check: %s has no floor in the floor file\n", crate; bad = 1; next }
    if (line !~ /^[0-9]+(\.[0-9]+)?%/) { printf "coverage-check: %s was not measured: %s\n", crate, line; bad = 1; next }
    got = line; sub(/%.*/, "", got); got += 0
    if (got < floor[crate]) { printf "coverage-check: %s dropped to %.2f%%, below its floor %.2f%%\n", crate, got, floor[crate]; bad = 1 }
    else printf "coverage-check: %s %.2f%% (floor %.2f%%)\n", crate, got, floor[crate]
  }
  END {
    if (rows == 0) { print "coverage-check: no table rows on stdin"; exit 1 }
    for (i = 1; i <= n; i++) if (!(order[i] in seen)) { printf "coverage-check: %s has a floor but no row in the table\n", order[i]; bad = 1 }
    exit bad ? 1 : 0
  }' "$FLOOR" -
