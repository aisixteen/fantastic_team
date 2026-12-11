#!/bin/sh
# sh scripts/coverage.sh — unit coverage per workspace crate, printed as a table (#147).
# For each member of the root Cargo.toml [workspace], in that order, it runs
#   cargo llvm-cov -p <package> --summary-only --ignore-filename-regex <other members>
# so a crate's numbers count only its own source files, reached by its own tests.
# The e2e/ workspace is not a member and is not run.
# Branch coverage needs a nightly toolchain (rustc's branch instrumentation is unstable):
#   RUSTUP_TOOLCHAIN=nightly sh scripts/coverage.sh
# With any other toolchain the branch column reads "not measured".
# Needs cargo-llvm-cov (cargo install cargo-llvm-cov) and the llvm-tools-preview component.
# Prints the table (Markdown) on stdout, progress on stderr.
# Exit 0: every crate's tests passed. Exit 1: a crate's run failed (its row says so).
# Exit 2: usage, or cargo-llvm-cov is missing.
set -u
ROOT=$(cd "$(dirname "$0")/.." && pwd)
LC_ALL=C
export LC_ALL

case "${1:-}" in
  "") ;;
  -h | --help) echo "usage: sh scripts/coverage.sh" >&2; exit 0 ;;
  *) echo "usage: sh scripts/coverage.sh" >&2; exit 2 ;;
esac

if ! cargo llvm-cov --version >/dev/null 2>&1; then
  echo "coverage: cargo llvm-cov not found; install it with: cargo install cargo-llvm-cov" >&2
  exit 2
fi

# The member paths listed in `members = [ ... ]` of the root Cargo.toml, one per line.
MEMBERS=$(awk '
  /^[[:space:]]*members[[:space:]]*=/ { on = 1 }
  on {
    line = $0
    while (match(line, /"[^"]*"/)) {
      print substr(line, RSTART + 1, RLENGTH - 2)
      line = substr(line, RSTART + RLENGTH)
    }
    if ($0 ~ /\]/) exit
  }' "$ROOT/Cargo.toml")
[ -n "$MEMBERS" ] || { echo "coverage: no workspace members in $ROOT/Cargo.toml" >&2; exit 2; }

# The `name` of the [package] section of a member's Cargo.toml.
package_name() {
  awk '
    /^\[/ { inpkg = ($0 == "[package]") }
    inpkg && /^[[:space:]]*name[[:space:]]*=/ {
      sub(/^[^"]*"/, ""); sub(/".*$/, ""); print; exit
    }' "$ROOT/$1/Cargo.toml"
}

BRANCH=""
if rustc -V 2>/dev/null | grep -q nightly; then BRANCH="--branch"; fi

LOG=$(mktemp "${TMPDIR:-/tmp}/coverage.XXXXXX") || exit 2
trap 'rm -f "$LOG"' EXIT

STATUS=0
echo "| crate | line coverage | branch coverage |"
echo "| --- | --- | --- |"
for MEMBER in $MEMBERS; do
  CRATE=$(basename "$MEMBER")
  PKG=$(package_name "$MEMBER")
  if [ -z "$PKG" ]; then
    echo "coverage: no [package] name in $MEMBER/Cargo.toml" >&2
    echo "| $CRATE | failed (no package name) | failed |"
    STATUS=1
    continue
  fi
  # Every other member's directory, so its files drop out of this crate's report.
  OTHERS=""
  for M in $MEMBERS; do
    [ "$M" = "$MEMBER" ] && continue
    OTHERS="${OTHERS:+$OTHERS|}$M/"
  done
  echo "coverage: $PKG ($MEMBER)" >&2
  # $BRANCH is empty or one word, so it is left unquoted on purpose.
  # shellcheck disable=SC2086
  if ! (cd "$ROOT" && cargo llvm-cov -p "$PKG" --summary-only $BRANCH \
      ${OTHERS:+--ignore-filename-regex "($OTHERS)"}) >"$LOG" 2>&1; then
    tail -40 "$LOG" >&2
    echo "coverage: $PKG failed" >&2
    echo "| $CRATE | failed (see the log above) | failed |"
    STATUS=1
    continue
  fi
  # The TOTAL row of llvm-cov's summary. Columns 8 to 10 are lines, missed lines and line
  # cover; 11 to 13 are branches, missed branches and branch cover.
  ROW=$(awk -v branch="$BRANCH" '
    $1 == "TOTAL" {
      lines = $8; missed = $9
      line = sprintf("%s (%d of %d lines)", $10, lines - missed, lines)
      if (NF >= 13 && $11 > 0) {
        br = sprintf("%s (%d of %d branches)", $13, $11 - $12, $11)
      } else if (branch == "") {
        br = "not measured (needs a nightly toolchain)"
      } else {
        br = "no branches"
      }
      printf "%s | %s", line, br
      found = 1
    }
    END { if (!found) exit 1 }' "$LOG") || {
    tail -40 "$LOG" >&2
    echo "coverage: no TOTAL row in the report for $PKG" >&2
    echo "| $CRATE | failed (no TOTAL row) | failed |"
    STATUS=1
    continue
  }
  echo "| $CRATE | $ROW |"
done
exit $STATUS
