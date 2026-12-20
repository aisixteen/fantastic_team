#!/bin/sh
# sh scripts/app.sh [--target <triple>] [--profile debug|release] — builds the desktop app (#37)
# the way aisixteen/fantastic's scripts/build/app.sh builds its app: a plain cargo build, no npm.
#   1. the headless `fantastic_team` CLI for the target, staged to ship beside the app (#377: the
#      installers carry both; the app runs its kernel in its own process and never starts the CLI)
#      app/binaries/fantastic_team-<triple>[.exe] (`bundle.externalBin` in app/tauri.bundle.json)
#   2. `fantastic_team_app` with the `tauri` feature and `tauri/custom-protocol` (the feature
#      `tauri build` adds for a production app), the version passed to tauri-build through
#      TAURI_CONFIG (a JSON string it merges into app/tauri.conf.json)
# Writes dist/fantastic_team_app-<triple>.tar holding both binaries and prints its path last.
# The environment comes from scripts/repro-env.sh, as for scripts/build.sh. On Linux the build
# needs the webkit2gtk 4.1 and gtk3 dev packages. Unsigned: signing is the maintainer's, on his
# laptop (app/README.md). scripts/bundle.sh makes the installers from these binaries.
. "$(dirname "$0")/app-env.sh"
app_parse_args "$@"
REPRO_SRC=$ROOT
REPRO_REPO=$ROOT
. "$ROOT/scripts/repro-env.sh"
cd "$ROOT"

if [ "$PROFILE" = release ]; then
  set -- --release
else
  set --
fi

app_say "cargo build -p fantastic-team --target $TARGET ($PROFILE)"
cargo build --locked "$@" --target "$TARGET" -p fantastic-team --bin fantastic_team
mkdir -p "$APP_DIR/binaries"
cp "$HEADLESS_BIN" "$SIDECAR"
app_say "staged the sidecar: app/binaries/$(basename "$SIDECAR")"

app_say "cargo build -p fantastic-team-app --features tauri,tauri/custom-protocol (version $VERSION)"
TAURI_CONFIG="{\"version\":\"$VERSION\"}" \
  cargo build --locked "$@" --target "$TARGET" -p fantastic-team-app --features tauri,tauri/custom-protocol

mkdir -p "$ROOT/dist"
OUT=$ROOT/dist/fantastic_team_app-$TARGET.tar
rm -f "$OUT"
tar -cf "$OUT" -C "$OUT_DIR" "fantastic_team_app$EXE" "fantastic_team$EXE"
app_say "wrote $OUT"
echo "$OUT"
