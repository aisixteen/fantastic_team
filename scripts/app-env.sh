# sh-sourced, not run: `. scripts/app-env.sh` (#37). Shared by scripts/app.sh and
# scripts/bundle.sh: their options, the target triple, the version and the paths of the
# desktop app's binaries.
#   --target <triple>          the Rust target (default: the host's, from `rustc -vV`)
#   --profile debug|release    default: release
# Sets ROOT, APP_DIR, TARGET, PROFILE, APP_OS (macos|windows|linux), EXE, VERSION, TARGET_DIR,
# OUT_DIR, APP_BIN, HEADLESS_BIN, SIDECAR and BUNDLES. VERSION is TEAM_VERSION when set, else
# the workspace version in Cargo.toml (as scripts/build.sh reads it).

set -eu
ROOT=$(cd "$(dirname "$0")/.." && pwd)
APP_DIR=$ROOT/app
PROFILE=release
TARGET=""

app_usage() {
  echo "usage: sh scripts/$(basename "$0") [--target <triple>] [--profile debug|release]"
}

app_parse_args() {
  while [ $# -gt 0 ]; do
    case "$1" in
      --target)
        [ $# -ge 2 ] || { app_usage >&2; exit 2; }
        TARGET=$2
        shift 2
        ;;
      --profile)
        [ $# -ge 2 ] || { app_usage >&2; exit 2; }
        PROFILE=$2
        shift 2
        ;;
      -h | --help) app_usage; exit 0 ;;
      *) echo "$(basename "$0"): unknown option '$1'" >&2; app_usage >&2; exit 2 ;;
    esac
  done
  case "$PROFILE" in
    debug | release) ;;
    *) echo "$(basename "$0"): --profile must be debug or release, not '$PROFILE'" >&2; exit 2 ;;
  esac
  [ -n "$TARGET" ] || TARGET=$(rustc -vV | sed -n 's/^host: //p')
  # The desktop targets: the app links the system webview (WebKitGTK and glibc on Linux).
  case "$TARGET" in
    *-apple-darwin) APP_OS=macos; EXE=""; BUNDLES=app,dmg ;;
    *-pc-windows-msvc) APP_OS=windows; EXE=.exe; BUNDLES=msi,nsis ;;
    *-unknown-linux-gnu) APP_OS=linux; EXE=""; BUNDLES=deb ;;
    *)
      echo "$(basename "$0"): the desktop app is built for *-apple-darwin, *-pc-windows-msvc or *-unknown-linux-gnu, not '$TARGET'" >&2
      exit 2
      ;;
  esac
  VERSION=${TEAM_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -1)}
  [ -n "$VERSION" ] || { echo "$(basename "$0"): no version in Cargo.toml and TEAM_VERSION is unset" >&2; exit 1; }
  # Absolute, so `cargo tauri bundle`, run in app/, reads the same target dir as the build.
  TARGET_DIR=${CARGO_TARGET_DIR:-$ROOT/target}
  case "$TARGET_DIR" in
    /* | [A-Za-z]:*) ;;
    *) TARGET_DIR=$ROOT/$TARGET_DIR ;;
  esac
  export CARGO_TARGET_DIR="$TARGET_DIR"
  OUT_DIR=$TARGET_DIR/$TARGET/$PROFILE
  APP_BIN=$OUT_DIR/fantastic_team_app$EXE
  HEADLESS_BIN=$OUT_DIR/fantastic_team$EXE
  # `bundle.externalBin` (app/tauri.bundle.json) names `binaries/fantastic_team`; the bundler
  # takes the file with the target triple appended.
  SIDECAR=$APP_DIR/binaries/fantastic_team-$TARGET$EXE
}

app_say() { echo "$(basename "$0" .sh): $*"; }
