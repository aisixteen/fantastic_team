#!/bin/sh
# sh tests/coverage_check.sh — tests for the coverage gate, scripts/coverage-check.sh, and for the
# table it reads, scripts/coverage.sh (#147). No coverage run happens here: scripts/coverage.sh runs
# in a small workspace of its own, with a fake `cargo` and `rustc` first on PATH.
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

# 8. a_floor_file_that_does_not_read_fails
printf 'alpha ninety\nbeta 50.5\n' >"$T/badfloor"
table '| alpha | 95.00% (95 of 100 lines) | x |' '| beta | 60.00% (6 of 10 lines) | x |' \
  | sh "$G" "$T/badfloor" >"$T/o8" 2>&1
r=$?
table '| alpha | 95.00% (95 of 100 lines) | x |' | sh "$G" "$T/nofloor" >"$T/o8b" 2>&1
r2=$?
if [ "$r" -eq 1 ] && grep -q 'bad floor line 1: alpha ninety' "$T/o8" \
  && [ "$r2" -eq 2 ] && grep -q 'no floor file at' "$T/o8b"; then ok a_floor_file_that_does_not_read_fails
else bad a_floor_file_that_does_not_read_fails "exit $r/$r2: $(cat "$T/o8" "$T/o8b")"; fi

# The table itself: a workspace of three members, and tools that log their command lines and answer
# as `cargo llvm-cov --summary-only` does (its TOTAL row: regions, functions, lines, branches).
W=$T/ws
mkdir -p "$W/scripts" "$W/crates/alpha" "$W/crates/beta" "$W/app" "$T/bin"
cp "$ROOT/scripts/coverage.sh" "$ROOT/scripts/coverage-check.sh" "$W/scripts/"
printf '[workspace]\nresolver = "2"\nmembers = [\n  "crates/alpha", "crates/beta",\n  "app",\n]\n' >"$W/Cargo.toml"
for m in crates/alpha crates/beta app; do
  printf '[lib]\nname = "not_the_package"\n\n[package]\nname = "pkg-%s"\n' "$(basename "$m")" >"$W/$m/Cargo.toml"
done
cat >"$T/bin/cargo" <<'EOF'
#!/bin/sh
printf '%s\n' "$*" >>"$FAKE_LOG"
if [ "$2" = --version ]; then
  [ "$FAKE_CASE" != no_tool ] || exit 101
  echo "cargo-llvm-cov 0.0.0"
  exit 0
fi
case "$FAKE_CASE $3" in
  "red pkg-beta") echo "test result: FAILED"; exit 101 ;;
  "red pkg-app") echo "no report" ;;
  *" pkg-alpha") echo "TOTAL 40 4 90.00% 8 0 100.00% 200 10 95.00% 20 5 75.00%" ;;
  *) echo "TOTAL 40 4 90.00% 8 0 100.00% 50 25 50.00% 0 0 -" ;;
esac
EOF
cat >"$T/bin/rustc" <<'EOF'
#!/bin/sh
echo "rustc 0.0.0${FAKE_CHANNEL:-} (fake)"
EOF
chmod +x "$T/bin/cargo" "$T/bin/rustc"
# measure <case> [channel]: scripts/coverage.sh in that workspace; sets r, fills $T/t.<case> and $T/l.<case>.
measure() {
  : >"$T/l.$1"
  PATH="$T/bin:$PATH" FAKE_CASE=$1 FAKE_CHANNEL="${2:-}" FAKE_LOG="$T/l.$1" \
    sh "$W/scripts/coverage.sh" >"$T/t.$1" 2>"$T/e.$1"
  r=$?
}

# 9. every_member_is_measured_on_its_own_files
measure green
want='| crate | line coverage | branch coverage |
| --- | --- | --- |
| alpha | 95.00% (190 of 200 lines) | 75.00% (15 of 20 branches) |
| beta | 50.00% (25 of 50 lines) | not measured (needs a nightly toolchain) |
| app | 50.00% (25 of 50 lines) | not measured (needs a nightly toolchain) |'
runs='llvm-cov --version
llvm-cov -p pkg-alpha --summary-only --ignore-filename-regex (crates/beta/|app/)
llvm-cov -p pkg-beta --summary-only --ignore-filename-regex (crates/alpha/|app/)
llvm-cov -p pkg-app --summary-only --ignore-filename-regex (crates/alpha/|crates/beta/)'
if [ "$r" -eq 0 ] && [ "$(cat "$T/t.green")" = "$want" ] && [ "$(cat "$T/l.green")" = "$runs" ]; then
  ok every_member_is_measured_on_its_own_files
else bad every_member_is_measured_on_its_own_files "exit $r: $(cat "$T/t.green" "$T/l.green" "$T/e.green")"; fi

# 10. a_nightly_toolchain_measures_branches
measure nightly -nightly
if [ "$r" -eq 0 ] && [ "$(grep -c -- '--summary-only --branch --ignore-filename-regex' "$T/l.nightly")" = 3 ] \
  && grep -qF '| beta | 50.00% (25 of 50 lines) | no branches |' "$T/t.nightly"; then
  ok a_nightly_toolchain_measures_branches
else bad a_nightly_toolchain_measures_branches "exit $r: $(cat "$T/t.nightly" "$T/l.nightly")"; fi

# 11. a_failed_run_has_its_row_and_stops_no_other
measure red
if [ "$r" -eq 1 ] && grep -qF '| alpha | 95.00% (190 of 200 lines) |' "$T/t.red" \
  && grep -qF '| beta | failed (see the log above) | failed |' "$T/t.red" \
  && grep -qF '| app | failed (no TOTAL row) | failed |' "$T/t.red" \
  && grep -q 'test result: FAILED' "$T/e.red"; then ok a_failed_run_has_its_row_and_stops_no_other
else bad a_failed_run_has_its_row_and_stops_no_other "exit $r: $(cat "$T/t.red" "$T/e.red")"; fi

# 12. the_gate_reads_the_table_as_it_is_printed
printf 'alpha 95.00\nbeta 50.00\napp 50.00\n' >"$T/wsfloor"
sh "$G" "$T/wsfloor" <"$T/t.green" >"$T/o12" 2>&1
r=$?
sh "$G" "$T/wsfloor" <"$T/t.red" >"$T/o12b" 2>&1
r2=$?
if [ "$r" -eq 0 ] && [ "$r2" -eq 1 ] && grep -q 'beta was not measured' "$T/o12b" \
  && grep -q 'app was not measured' "$T/o12b"; then ok the_gate_reads_the_table_as_it_is_printed
else bad the_gate_reads_the_table_as_it_is_printed "exit $r/$r2: $(cat "$T/o12" "$T/o12b")"; fi

# 13. without_cargo_llvm_cov_nothing_is_measured
measure no_tool
if [ "$r" -eq 2 ] && [ ! -s "$T/t.no_tool" ] && grep -q 'cargo install cargo-llvm-cov' "$T/e.no_tool"; then
  ok without_cargo_llvm_cov_nothing_is_measured
else bad without_cargo_llvm_cov_nothing_is_measured "exit $r: $(cat "$T/t.no_tool" "$T/e.no_tool")"; fi

echo "coverage_check: $PASS passed, $FAIL failed"
[ "$FAIL" -eq 0 ]
