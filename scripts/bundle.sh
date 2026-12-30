#!/bin/sh
# sh scripts/bundle.sh [--target <triple>] — the desktop app's installers for one OS (#37),
# unsigned, packed from the binaries scripts/app.sh built. As aisixteen/fantastic packs its app:
# `cargo tauri bundle --no-sign --no-binary-patching` on binaries already built, run in the folder
# that holds tauri.conf.json and the crate's Cargo.toml (app/). The bundles follow the target:
#   *-apple-darwin       app,dmg    the .app is kept too: it is what gets signed before the DMG
#   *-pc-windows-msvc    msi,nsis
#   *-unknown-linux-gnu  deb        no AppImage (dropped in #209); Flatpak is fantastic#82, parked
# Each OS bundles on itself: the .app and DMG on a Mac, the msi and NSIS setup on Windows, the
# .deb on Linux. Needs the Tauri CLI: cargo install tauri-cli --version 2.12.1 --locked.
# Release only. Writes, and prints last:
#   dist/installers/   fantastic_team_app-<triple>.dmg | .msi and -setup.exe | .deb, and the
#                      SHA256SUMS, MD5SUMS and RELEASE-INFO.txt of scripts/checksums.sh
#   dist/to-sign/      macOS: the .app as a tar; Windows: the two .exe files as a tar
# Nothing is signed here: signing is the maintainer's, on his laptop (app/README.md).
. "$(dirname "$0")/app-env.sh"
app_parse_args "$@"
[ "$PROFILE" = release ] || { echo "bundle.sh: release installers only (--profile $PROFILE)" >&2; exit 2; }

for f in "$APP_BIN" "$SIDECAR"; do
  [ -f "$f" ] || {
    echo "bundle.sh: $f is missing: run sh scripts/app.sh --target $TARGET first" >&2
    exit 1
  }
done
cargo tauri --version >/dev/null 2>&1 || {
  echo "bundle.sh: cargo-tauri is missing: cargo install tauri-cli --version 2.12.1 --locked" >&2
  exit 1
}

app_say "cargo tauri bundle --bundles $BUNDLES --target $TARGET (version $VERSION, unsigned)"
# CI=true: the DMG is made without asking Finder to arrange its window. That needs a right a person
# gives in a dialog, and the bundle fails when nobody answers it.
(cd "$APP_DIR" && CI=true cargo tauri bundle --ci --bundles "$BUNDLES" --target "$TARGET" \
  --no-sign --no-binary-patching \
  --config tauri.bundle.json --config "{\"version\":\"$VERSION\"}")

B=$OUT_DIR/bundle
INST=$ROOT/dist/installers
SIGN=$ROOT/dist/to-sign
mkdir -p "$INST"

# Exactly one file matches "$@" (a bundle name may hold a space): its path is in ONE.
one() {
  { [ "$#" -eq 1 ] && [ -e "$1" ]; } || { echo "bundle.sh: expected one file, found $#: $*" >&2; exit 1; }
  ONE=$1
}

case "$APP_OS" in
  macos)
    one "$B"/dmg/*.dmg
    cp "$ONE" "$INST/fantastic_team_app-$TARGET.dmg"
    one "$B"/macos/*.app
    [ "$(basename "$ONE")" = "Fantastic Team.app" ] || { echo "bundle.sh: the app is $ONE, not Fantastic Team.app" >&2; exit 1; }
    # every installer ships the headless CLI beside the app (#377)
    cmp "$ONE/Contents/MacOS/fantastic_team" "$SIDECAR"
    mkdir -p "$SIGN"
    tar -cf "$SIGN/fantastic_team_app-$TARGET.app.tar" -C "$B/macos" "Fantastic Team.app"
    ;;
  windows)
    one "$B"/msi/*.msi
    cp "$ONE" "$INST/fantastic_team_app-$TARGET.msi"
    one "$B"/nsis/*-setup.exe
    cp "$ONE" "$INST/fantastic_team_app-$TARGET-setup.exe"
    mkdir -p "$SIGN"
    tar -cf "$SIGN/fantastic_team_app-$TARGET.exe.tar" -C "$OUT_DIR" fantastic_team_app.exe fantastic_team.exe
    ;;
  linux)
    one "$B"/deb/*.deb
    cp "$ONE" "$INST/fantastic_team_app-$TARGET.deb"
    if command -v dpkg-deb >/dev/null 2>&1; then
      dpkg-deb -c "$INST/fantastic_team_app-$TARGET.deb" | grep -q ' \./usr/bin/fantastic_team$' \
        || { echo "bundle.sh: the .deb carries no usr/bin/fantastic_team" >&2; exit 1; }
    fi
    ;;
esac

sh "$ROOT/scripts/checksums.sh" "$INST"
ls "$INST"
echo "$INST"
