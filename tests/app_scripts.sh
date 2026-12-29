#!/bin/sh
# sh tests/app_scripts.sh — tests for the desktop app's build and bundle scripts (#37):
# scripts/app-env.sh, scripts/app.sh and scripts/bundle.sh. No real build runs: the scripts run
# in a copy of the repository's script folder, with a fake `cargo` and `rustc` first on PATH that
# log their command lines and write the files a build and a bundle would write.
set -u
# `sort` and `ls` order file names by byte, whatever the host locale.
LC_ALL=C
export LC_ALL
ROOT=$(cd "$(dirname "$0")/.." && pwd)
T=$(mktemp -d "${TMPDIR:-/tmp}/app_scripts.XXXXXX")
T=$(cd "$T" && pwd) # as the scripts print it: a Mac's TMPDIR ends in a slash
trap 'rm -rf "$T"' EXIT
PASS=0
FAIL=0
ok() { PASS=$((PASS + 1)); echo "ok   $1"; }
bad() { FAIL=$((FAIL + 1)); echo "FAIL $1${2:+ — $2}"; }

# The fake tools. `cargo build ... --target T ... -p P` writes P's binary under
# $CARGO_TARGET_DIR/T/<profile>/; `cargo tauri bundle` writes what the bundler would, and for
# macOS copies the staged sidecar into the .app, as `bundle.externalBin` does.
mkdir -p "$T/bin"
cat >"$T/bin/cargo" <<'EOF'
#!/bin/sh
printf '%s|%s|%s\n' "$(pwd)" "${TAURI_CONFIG:-}" "$*" >>"$FAKE_LOG"
target=""
profile=debug
pkg=""
bundles=""
prev=""
for a in "$@"; do
  case "$prev" in
    --target) target=$a ;;
    -p) pkg=$a ;;
    --bundles) bundles=$a ;;
  esac
  [ "$a" = --release ] && profile=release
  prev=$a
done
exe=""
case "$target" in *-windows-*) exe=.exe ;; esac
case "$1" in
  build)
    d="$CARGO_TARGET_DIR/$target/$profile"
    mkdir -p "$d"
    case "$pkg" in
      fantastic-team) printf 'headless %s\n' "$target" >"$d/fantastic_team$exe" ;;
      fantastic-team-app) printf 'app %s\n' "$target" >"$d/fantastic_team_app$exe" ;;
    esac
    ;;
  tauri)
    [ "$2" = --version ] && { echo "tauri-cli 2.12.1"; exit 0; }
    b="$CARGO_TARGET_DIR/$target/release/bundle"
    for k in $(echo "$bundles" | tr ',' ' '); do
      case "$k" in
        app)
          m="$b/macos/Fantastic Team.app/Contents/MacOS"
          mkdir -p "$m"
          cp "binaries/fantastic_team-$target" "$m/fantastic_team"
          ;;
        dmg) mkdir -p "$b/dmg" && echo dmg >"$b/dmg/Fantastic Team_0.1.0_aarch64.dmg" ;;
        msi) mkdir -p "$b/msi" && echo msi >"$b/msi/Fantastic Team_0.1.0_x64_en-US.msi" ;;
        nsis) mkdir -p "$b/nsis" && echo nsis >"$b/nsis/Fantastic Team_0.1.0_x64-setup.exe" ;;
        deb) mkdir -p "$b/deb" && echo deb >"$b/deb/Fantastic Team_0.1.0_amd64.deb" ;;
      esac
    done
    ;;
esac
EOF
cat >"$T/bin/rustc" <<'EOF'
#!/bin/sh
echo "rustc 0.0.0"
echo "host: x86_64-unknown-linux-gnu"
EOF
# dpkg-deb would read the fake .deb as a broken archive: a fake one lists the sidecar.
cat >"$T/bin/dpkg-deb" <<'EOF'
#!/bin/sh
echo "-rwxr-xr-x root/root 1 2026-01-01 00:00 ./usr/bin/fantastic_team"
EOF
chmod +x "$T/bin/cargo" "$T/bin/rustc" "$T/bin/dpkg-deb"

# A fresh copy of the scripts, the workspace version and the bundle fragment.
fresh() {
  R=$T/repo.$1
  rm -rf "$R"
  mkdir -p "$R/scripts" "$R/app"
  for f in app-env.sh app.sh bundle.sh repro-env.sh checksums.sh; do
    cp "$ROOT/scripts/$f" "$R/scripts/$f"
  done
  cp "$ROOT/app/tauri.bundle.json" "$R/app/"
  printf '[workspace.package]\nversion = "9.8.7"\n' >"$R/Cargo.toml"
  LOG=$T/log.$1
  : >"$LOG"
}
# run <name> <script> [args]: the script in the copy, its output in $T/out.<name>; sets RC.
run() {
  n=$1
  s=$2
  shift 2
  (cd "$R" && env -u CARGO_TARGET_DIR -u TEAM_VERSION PATH="$T/bin:$PATH" FAKE_LOG="$LOG" \
    sh "scripts/$s" "$@") >"$T/out.$n" 2>&1
  RC=$?
}

# 1. app_builds_both_binaries_locked_and_stages_the_sidecar
fresh linux
run linux app.sh --target x86_64-unknown-linux-gnu
R1=$R
lines=$(grep -c '' "$LOG")
first=$(sed -n 1p "$LOG")
second=$(sed -n 2p "$LOG")
tarlist=$(tar -tf "$R1/dist/fantastic_team_app-x86_64-unknown-linux-gnu.tar" 2>/dev/null | sort | tr '\n' ' ')
if [ "$RC" = 0 ] && [ "$lines" = 2 ] \
  && [ "$first" = "$R1||build --locked --release --target x86_64-unknown-linux-gnu -p fantastic-team --bin fantastic_team" ] \
  && [ "$second" = "$R1|{\"version\":\"9.8.7\"}|build --locked --release --target x86_64-unknown-linux-gnu -p fantastic-team-app --features tauri,tauri/custom-protocol" ] \
  && [ "$(cat "$R1/app/binaries/fantastic_team-x86_64-unknown-linux-gnu")" = "headless x86_64-unknown-linux-gnu" ] \
  && [ "$tarlist" = "fantastic_team fantastic_team_app " ] \
  && [ "$(tail -1 "$T/out.linux")" = "$R1/dist/fantastic_team_app-x86_64-unknown-linux-gnu.tar" ]; then
  ok app_builds_both_binaries_locked_and_stages_the_sidecar
else
  bad app_builds_both_binaries_locked_and_stages_the_sidecar "rc=$RC tar='$tarlist' $(cat "$LOG" "$T/out.linux")"
fi

# 2. app_windows_names_carry_exe_and_debug_drops_release
fresh win
run win app.sh --target x86_64-pc-windows-msvc --profile debug
tarlist=$(tar -tf "$R/dist/fantastic_team_app-x86_64-pc-windows-msvc.tar" 2>/dev/null | sort | tr '\n' ' ')
if [ "$RC" = 0 ] && [ -f "$R/app/binaries/fantastic_team-x86_64-pc-windows-msvc.exe" ] \
  && [ "$tarlist" = "fantastic_team.exe fantastic_team_app.exe " ] \
  && ! grep -q -- '--release' "$LOG" && [ "$(grep -c -- '--locked' "$LOG")" = 2 ]; then
  ok app_windows_names_carry_exe_and_debug_drops_release
else
  bad app_windows_names_carry_exe_and_debug_drops_release "rc=$RC tar='$tarlist' $(cat "$LOG" "$T/out.win")"
fi

# 3. app_defaults_to_the_host_and_honours_team_version
fresh host
(cd "$R" && env -u CARGO_TARGET_DIR PATH="$T/bin:$PATH" FAKE_LOG="$LOG" TEAM_VERSION=1.2.3 \
  sh scripts/app.sh) >"$T/out.host" 2>&1
RC=$?
if [ "$RC" = 0 ] && grep -q -- '--target x86_64-unknown-linux-gnu' "$LOG" \
  && grep -qF '|{"version":"1.2.3"}|' "$LOG"; then
  ok app_defaults_to_the_host_and_honours_team_version
else
  bad app_defaults_to_the_host_and_honours_team_version "rc=$RC $(cat "$LOG" "$T/out.host")"
fi

# 4. bundle_picks_the_installers_per_os_unsigned
# The macOS, Windows and Linux bundles as app-env.sh maps them, each from app/, unsigned.
bundle_ok=1
detail=""
for case in "mac aarch64-apple-darwin app,dmg" "win2 x86_64-pc-windows-msvc msi,nsis" "deb x86_64-unknown-linux-gnu deb"; do
  set -- $case
  fresh "$1"
  run "$1-app" app.sh --target "$2"
  : >"$LOG"
  run "$1" bundle.sh --target "$2"
  want="$R/app||tauri bundle --ci --bundles $3 --target $2 --no-sign --no-binary-patching --config tauri.bundle.json --config {\"version\":\"9.8.7\"}"
  got=$(grep 'tauri bundle' "$LOG")
  if [ "$RC" != 0 ] || [ "$got" != "$want" ]; then
    bundle_ok=0
    detail="$detail [$2 rc=$RC got='$got' $(cat "$T/out.$1")]"
  fi
  eval "R_$1=\$R"
done
if [ "$bundle_ok" = 1 ]; then
  ok bundle_picks_the_installers_per_os_unsigned
else
  bad bundle_picks_the_installers_per_os_unsigned "$detail"
fi

# 5. bundle_names_the_installers_and_checksums_them
list() { (cd "$1" 2>/dev/null && ls | tr '\n' ' '); }
mac=$(list "$R_mac/dist/installers")
win=$(list "$R_win2/dist/installers")
deb=$(list "$R_deb/dist/installers")
names_ok=1
[ "$mac" = "MD5SUMS RELEASE-INFO.txt SHA256SUMS fantastic_team_app-aarch64-apple-darwin.dmg " ] || names_ok=0
[ "$win" = "MD5SUMS RELEASE-INFO.txt SHA256SUMS fantastic_team_app-x86_64-pc-windows-msvc-setup.exe fantastic_team_app-x86_64-pc-windows-msvc.msi " ] || names_ok=0
[ "$deb" = "MD5SUMS RELEASE-INFO.txt SHA256SUMS fantastic_team_app-x86_64-unknown-linux-gnu.deb " ] || names_ok=0
grep -q '  fantastic_team_app-aarch64-apple-darwin.dmg$' "$R_mac/dist/installers/SHA256SUMS" || names_ok=0
[ "$(list "$R_mac/dist/to-sign")" = "fantastic_team_app-aarch64-apple-darwin.app.tar " ] || names_ok=0
tar -tf "$R_mac/dist/to-sign/fantastic_team_app-aarch64-apple-darwin.app.tar" | grep -q '^Fantastic Team.app/Contents/MacOS/fantastic_team$' || names_ok=0
[ "$(tar -tf "$R_win2/dist/to-sign/fantastic_team_app-x86_64-pc-windows-msvc.exe.tar" | sort | tr '\n' ' ')" = "fantastic_team.exe fantastic_team_app.exe " ] || names_ok=0
[ ! -d "$R_deb/dist/to-sign" ] || names_ok=0
if [ "$names_ok" = 1 ]; then
  ok bundle_names_the_installers_and_checksums_them
else
  bad bundle_names_the_installers_and_checksums_them "mac='$mac' win='$win' deb='$deb'"
fi

# 6. bundle_refuses_without_the_built_binaries
fresh nobin
run nobin bundle.sh --target x86_64-unknown-linux-gnu
if [ "$RC" = 1 ] && grep -q 'run sh scripts/app.sh --target x86_64-unknown-linux-gnu first' "$T/out.nobin" \
  && ! grep -q 'tauri' "$LOG"; then
  ok bundle_refuses_without_the_built_binaries
else
  bad bundle_refuses_without_the_built_binaries "rc=$RC $(cat "$T/out.nobin" "$LOG")"
fi

# 7. bundle_refuses_a_mac_app_without_the_sidecar
# Every installer ships the headless CLI beside the app (#377): a .app without it fails.
fresh nosc
run nosc-app app.sh --target aarch64-apple-darwin
sed 's|cp "binaries/fantastic_team-$target" "$m/fantastic_team"|echo other >"$m/fantastic_team"|' \
  "$T/bin/cargo" >"$T/nosc-cargo"
mkdir -p "$T/bin2"
cp "$T/nosc-cargo" "$T/bin2/cargo"
chmod +x "$T/bin2/cargo"
(cd "$R" && env -u CARGO_TARGET_DIR PATH="$T/bin2:$T/bin:$PATH" FAKE_LOG="$LOG" \
  sh scripts/bundle.sh --target aarch64-apple-darwin) >"$T/out.nosc" 2>&1
RC=$?
if [ "$RC" != 0 ] && [ ! -f "$R/dist/installers/SHA256SUMS" ]; then
  ok bundle_refuses_a_mac_app_without_the_sidecar
else
  bad bundle_refuses_a_mac_app_without_the_sidecar "rc=$RC $(cat "$T/out.nosc")"
fi

# 8. scripts_refuse_other_targets_and_a_debug_bundle
fresh refuse
r_ok=1
for t in x86_64-unknown-linux-musl wasm32-unknown-unknown aarch64-linux-android; do
  run "refuse-$t" app.sh --target "$t"
  [ "$RC" = 2 ] || r_ok=0
  run "refuse-b-$t" bundle.sh --target "$t"
  [ "$RC" = 2 ] || r_ok=0
done
run refuse-debug bundle.sh --target x86_64-unknown-linux-gnu --profile debug
[ "$RC" = 2 ] || r_ok=0
run refuse-opt app.sh --sign
[ "$RC" = 2 ] || r_ok=0
[ ! -s "$LOG" ] || r_ok=0
if [ "$r_ok" = 1 ]; then
  ok scripts_refuse_other_targets_and_a_debug_bundle
else
  bad scripts_refuse_other_targets_and_a_debug_bundle "$(cat "$LOG")"
fi

# 9. scripts_never_sign
# No command line (the # comments aside) signs or names a signing tool or identity.
sign_ok=1
for f in app-env.sh app.sh bundle.sh; do
  if grep -v '^[[:space:]]*#' "$ROOT/scripts/$f" | grep -v -- '--no-sign' \
    | grep -qi 'codesign\|signtool\|notar\|APPLE_\|TAURI_SIGNING\|--sign\|certificate'; then
    sign_ok=0
  fi
done
# The bundle command, its continued lines joined, carries --no-sign.
bundle_cmd=$(grep -v '^[[:space:]]*#' "$ROOT/scripts/bundle.sh" \
  | awk '{ if (sub(/\\$/, "")) { buf = buf $0; next } print buf $0; buf = "" }' \
  | grep 'cargo tauri bundle --ci')
[ "$(printf '%s\n' "$bundle_cmd" | grep -c 'cargo tauri bundle')" = 1 ] || sign_ok=0
printf '%s\n' "$bundle_cmd" | grep -q -- '--no-sign' || sign_ok=0
if [ "$sign_ok" = 1 ]; then
  ok scripts_never_sign
else
  bad scripts_never_sign
fi

# 10. bundle_refuses_a_deb_without_the_headless_cli
# The .deb ships the headless CLI too (#377): one that lists the app alone fails, before any checksum.
fresh nocli
run nocli-app app.sh --target x86_64-unknown-linux-gnu
mkdir -p "$T/bin3"
cat >"$T/bin3/dpkg-deb" <<'EOF'
#!/bin/sh
echo "-rwxr-xr-x root/root 1 2026-01-01 00:00 ./usr/bin/fantastic_team_app"
EOF
chmod +x "$T/bin3/dpkg-deb"
(cd "$R" && env -u CARGO_TARGET_DIR PATH="$T/bin3:$T/bin:$PATH" FAKE_LOG="$LOG" \
  sh scripts/bundle.sh --target x86_64-unknown-linux-gnu) >"$T/out.nocli" 2>&1
RC=$?
if [ "$RC" = 1 ] && grep -q 'the .deb carries no usr/bin/fantastic_team' "$T/out.nocli" \
  && [ ! -f "$R/dist/installers/SHA256SUMS" ]; then
  ok bundle_refuses_a_deb_without_the_headless_cli
else
  bad bundle_refuses_a_deb_without_the_headless_cli "rc=$RC $(cat "$T/out.nocli")"
fi

echo "app_scripts: $PASS passed, $FAIL failed"
[ "$FAIL" = 0 ]
