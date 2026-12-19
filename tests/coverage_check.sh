#!/bin/sh
# sh tests/coverage_check.sh — tests for the coverage gate, scripts/coverage-check.sh (#147).
# The gate reads a table in the form scripts/coverage.sh prints; no coverage run happens here.
set -u
LC_ALL=C
export LC_ALL
ROOT=$(cd "$(dirname "$0")/.." && pwd)
G="$ROOT/scripts/coverage-check.sh"
T=$(mktemp -d "${TMPDIR:-/tmp}/coverage_check.XXXXXX")
trap 'rm -rf "$T"' EXIT
PASS=0
FAIL=0
ok() { PASS=$((PASS + 1)); echo "ok   $1"; }
bad() { FAIL=$((FAIL + 1)); echo "FAIL $1${2:+ — $2}"; }

printf '# floors\nalpha 90.00\n\nbeta 50.5\n' >"$T/floor"
head='| crate | line coverage | branch coverage |
| --- | --- | --- |'
table() { printf '%s\n' "$head"; for r in "$@"; do printf '%s\n' "$r"; done; }

# 1. at_or_above_every_floor_passes
table '| alpha | 90.00% (90 of 100 lines) | not measured |' '| beta | 77.10% (771 of 1000 lines) | no branches |' \
  | sh "$G" "$T/floor" >"$T/o1" 2>&1
r=$?
if [ "$r" -eq 0 ] && grep -q 'alpha 90.00% (floor 90.00%)' "$T/o1"; then ok at_or_above_every_floor_passes
else bad at_or_above_every_floor_passes "exit $r: $(cat "$T/o1")"; fi

# 2. a_drop_below_a_floor_fails
table '| alpha | 89.99% (8999 of 10000 lines) | not measured |' '| beta | 60.00% (6 of 10 lines) | no branches |' \
  | sh "$G" "$T/floor" >"$T/o2" 2>&1
r=$?
if [ "$r" -eq 1 ] && grep -q 'alpha dropped to 89.99%, below its floor 90.00%' "$T/o2"; then ok a_drop_below_a_floor_fails
else bad a_drop_below_a_floor_fails "exit $r: $(cat "$T/o2")"; fi

# 3. a_failed_crate_run_fails
table '| alpha | failed (see the log above) | failed |' '| beta | 60.00% (6 of 10 lines) | no branches |' \
  | sh "$G" "$T/floor" >"$T/o3" 2>&1
r=$?
if [ "$r" -eq 1 ] && grep -q 'alpha was not measured' "$T/o3"; then ok a_failed_crate_run_fails
else bad a_failed_crate_run_fails "exit $r: $(cat "$T/o3")"; fi

# 4. a_crate_with_no_floor_fails
table '| alpha | 95.00% (95 of 100 lines) | x |' '| beta | 60.00% (6 of 10 lines) | x |' '| gamma | 99.00% (99 of 100 lines) | x |' \
  | sh "$G" "$T/floor" >"$T/o4" 2>&1
r=$?
if [ "$r" -eq 1 ] && grep -q 'gamma has no floor' "$T/o4"; then ok a_crate_with_no_floor_fails
else bad a_crate_with_no_floor_fails "exit $r: $(cat "$T/o4")"; fi

# 5. a_floor_with_no_row_fails
table '| alpha | 95.00% (95 of 100 lines) | x |' | sh "$G" "$T/floor" >"$T/o5" 2>&1
r=$?
if [ "$r" -eq 1 ] && grep -q 'beta has a floor but no row' "$T/o5"; then ok a_floor_with_no_row_fails
else bad a_floor_with_no_row_fails "exit $r: $(cat "$T/o5")"; fi

# 6. an_empty_table_fails
printf '' | sh "$G" "$T/floor" >"$T/o6" 2>&1
r=$?
if [ "$r" -eq 1 ] && grep -q 'no table rows' "$T/o6"; then ok an_empty_table_fails
else bad an_empty_table_fails "exit $r: $(cat "$T/o6")"; fi

# 7. the_shipped_floor_names_every_workspace_member
members=$(awk '/^[[:space:]]*members[[:space:]]*=/ { on = 1 } on { line = $0
    while (match(line, /"[^"]*"/)) { m = substr(line, RSTART + 1, RLENGTH - 2); sub(/.*\//, "", m); print m; line = substr(line, RSTART + RLENGTH) }
    if ($0 ~ /\]/) exit }' "$ROOT/Cargo.toml" | sort)
floors=$(awk '$0 !~ /^[[:space:]]*(#|$)/ { print $1 }' "$ROOT/scripts/coverage-floor.txt" | sort)
if [ -n "$members" ] && [ "$members" = "$floors" ]; then ok the_shipped_floor_names_every_workspace_member
else bad the_shipped_floor_names_every_workspace_member "members [$members] floors [$floors]"; fi

echo "coverage_check: $PASS passed, $FAIL failed"
[ "$FAIL" -eq 0 ]
