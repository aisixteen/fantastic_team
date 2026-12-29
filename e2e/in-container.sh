#!/bin/sh
# Run the built end-to-end program of the team in a rootless podman container
# (aisixteen/fantastic#1286): a test, and a model that drives one, sees neither this machine's
# home folder, nor its other files, nor the sources of the tests. The twin of fantastic's own
# e2e/in-container.sh: the same root, the same small /etc, the same rules.
#
#   cargo build --manifest-path e2e/Cargo.toml --locked
#   cargo build --locked -p fantastic-team --bin fantastic_team \
#       -p fantastic-team-app --bin fantastic_team_app
#   E2E_ARTIFACTS=target/debug e2e/in-container.sh --free --no-model --lanes 999
#
# Every argument goes to the program as it is, and its exit code is this script's; 2 is this
# script's own refusal. Nothing is built or downloaded. README.md ("In a container") says what
# the container holds.
set -eu

die() {
    echo "in-container: $*" >&2
    exit 2
}

[ "$(uname -s)" = Linux ] || die "it needs Linux: the container runs on this machine's own /usr"
command -v podman >/dev/null 2>&1 || die "podman is not installed"
[ "$(id -u)" != 0 ] || die "start it as an ordinary user: podman run by root is not rootless"

E2E=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
REPO=$(CDPATH= cd -- "$E2E/.." && pwd -P)

# ── what is run ─────────────────────────────────────────────────────────────
# The container holds no source and no toolchain, so the team is prebuilt: its binary, and the
# app shell that the tests look for beside it.
[ -n "${E2E_ARTIFACTS:-}" ] ||
    die "E2E_ARTIFACTS is unset: build fantastic_team and fantastic_team_app first and name their folder"
[ -d "$E2E_ARTIFACTS" ] || die "E2E_ARTIFACTS is not a folder: $E2E_ARTIFACTS"
artifacts=$(CDPATH= cd -- "$E2E_ARTIFACTS" && pwd -P)
for b in fantastic_team fantastic_team_app; do
    [ -f "$artifacts/$b" ] && [ -x "$artifacts/$b" ] ||
        die "E2E_ARTIFACTS has no program $b: $artifacts"
done

# The newer of the debug and the release build.
target=${CARGO_TARGET_DIR:-$E2E/target}
program=
for p in "$target/debug/fantastic-team-e2e" "$target/release/fantastic-team-e2e"; do
    [ -x "$p" ] || continue
    if [ -z "$program" ] || [ "$p" -nt "$program" ]; then program=$p; fi
done
[ -n "$program" ] ||
    die "no built program in $target: cargo build --manifest-path e2e/Cargo.toml --locked"
program=$(CDPATH= cd -- "$(dirname -- "$program")" && pwd -P)/fantastic-team-e2e

# ── what is left behind, and what is not ────────────────────────────────────
stamp=$(date +%Y%m%d-%H%M%S)-$$
name=fantastic-team-e2e-$stamp
work=$(mktemp -d "${TMPDIR:-/tmp}/$name.XXXXXX")
run=
client=
cleanup() {
    trap '' INT TERM HUP
    podman rm --force --ignore --time 30 "$name" >/dev/null ||
        echo "in-container: the container may still be there: podman rm --force $name" >&2
    # a file podman made in the root belongs to one of the user's subordinate ids
    rm -rf "$work" 2>/dev/null || podman unshare rm -rf "$work"
    # a run that wrote nothing (--list, a refusal) leaves no folder
    [ -z "$run" ] || rmdir "$run" 2>/dev/null || :
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP

# podman's --volume and --tmpfs split at a colon
for p in "$REPO" "$artifacts" "$program" "$work"; do
    case $p in *:*) die "a path with a colon cannot be mounted: $p" ;; esac
done

# ── the root: this machine's /usr and /opt, a small /etc, nothing else ──────
root=$work/root
home=/home/e2e
mkdir -p "$root/etc" "$root/usr" "$root/opt" "$root/artifacts" "$root$home" "$root$REPO" \
    "$root/proc" "$root/sys" "$root/dev" "$root/run" "$root/tmp" "$root/var/tmp"
: >"$root/fantastic-team-e2e"

set -- "$root" /fantastic-team-e2e "$@"
# the two programs by name: the folder may be cargo's own, with everything else it built
for b in fantastic_team fantastic_team_app; do
    : >"$root/artifacts/$b"
    set -- --volume "$artifacts/$b:/artifacts/$b:ro" "$@"
done
set -- --volume /usr:/usr:ro "$@"
[ ! -d /opt ] || set -- --volume /opt:/opt:ro "$@"
for d in bin sbin lib lib32 lib64 libx32; do
    if [ -L "/$d" ]; then
        ln -s "$(readlink "/$d")" "$root/$d"
    elif [ -d "/$d" ]; then
        mkdir "$root/$d"
        set -- --volume "/$d:/$d:ro" "$@"
    fi
done

# /etc BY NAME: what the dynamic loader, TLS, fonts, Python and the browsers read. Nothing
# that is not on this list is copied, so no shadow file, ssh key or sudoers.
for f in alternatives ca-certificates/extracted chromium.d crypto-policies fonts gtk-3.0 \
    ld.so.cache ld.so.conf ld.so.conf.d localtime mime.types os-release \
    pki/ca-trust/extracted pki/tls/cert.pem pki/tls/certs pki/tls/openssl.cnf \
    protocols services ssl/cert.pem ssl/certs ssl/openssl.cnf; do
    [ -e "/etc/$f" ] || continue
    (cd /etc && cp -RP --parents -- "$f" "$root/etc/")
done
cat >"$root/etc/passwd" <<END
root:x:0:0:root:/:/bin/sh
e2e:x:$(id -u):$(id -g):e2e:$home:/bin/sh
nobody:x:65534:65534:nobody:/:/bin/false
END
cat >"$root/etc/group" <<END
root:x:0:
e2e:x:$(id -g):
nogroup:x:65534:
END
cat >"$root/etc/nsswitch.conf" <<END
passwd: files
group: files
hosts: files dns
END
# podman mounts its own over these three
: >"$root/etc/hosts"
: >"$root/etc/hostname"
: >"$root/etc/resolv.conf"

# ── the repo's place: a copy of what the program reads at run time ─────────
# The program looks for its files where it was built, so the copy is mounted there. No test's
# source is in it (probe.rs), nor its README, nor .git. A file the program or a probe starts to
# read has to be added here.
tree=$work/tree
mkdir -p "$tree/e2e/runs"
cd "$REPO"
keep() { cp -R --parents -t "$tree" -- "$@"; }
# the suite: each test's yaml, and the bundles a cli test (and its real-model twin) lays into the
# team's folder
find e2e/tests -type f \( -name test.yaml -o -name bundle.yaml \) \
    -exec cp --parents -t "$tree" -- {} +
# the scripted model's lines, unless a real model plays: a script is the solution of the task its
# real-model twin sets, and no test with a real model reads one
if [ -z "${BACKEND:-}" ]; then
    find e2e/tests -type f -name script.json -exec cp --parents -t "$tree" -- {} +
fi
# the model plug's sampling knobs (src/real.rs), when this machine has them
[ ! -f e2e/sampling.json ] || keep e2e/sampling.json
# cli/hosted_openai_wire_home lays the records that the product's README documents
keep README.md
# src/cli.rs (bundles_served) lists the NAMES of the shipped bundles, which are compiled into
# the binary: without the folders that check would pass on an empty list
for d in crates/team/bundles/*/; do mkdir -p "$tree/$d"; done
# bundles/one_store_survives_restart holds a created worker's record against its card
keep crates/team/bundles/worker/bundle.yaml

# THE RUN FOLDER, the one place of this machine that can be written: a new one for each run, so
# no earlier run's logs are in sight.
run=$E2E/runs/container-$stamp
mkdir -p "$run"
set -- --volume "$tree:$REPO:ro" --volume "$run:$REPO/e2e/runs" "$@"
echo "in-container: this run's logs are in $run" >&2

# ── the environment ─────────────────────────────────────────────────────────
# Passed BY NAME: podman reads the value from its own environment, so no value, a key's
# least of all, is on a command line. One that is unset here is unset there.
# The launcher and the browser (fantastic's src/runner.rs, src/cdp/chrome.rs):
for v in LANES CHROME; do
    set -- --env "$v" "$@"
done
# The model plug (src/real.rs, over fantastic's src/ai/backends.rs):
for v in BACKEND FANTASTIC_AI_MODEL MAX_TOKENS CTX CALL_FORM REPEAT_CHECK \
    VLLM_ENDPOINT VLLM_API_KEY VLLM_DIALECT VLLM_KV_SLOTS VLLM_KV_OVERFLOW \
    OPENAI_ENDPOINT OPENAI_API_KEY \
    ANTHROPIC_ENDPOINT ANTHROPIC_API_KEY ANTHROPIC_CACHING \
    ANTHROPIC_PRICE_INPUT_PER_MTOK ANTHROPIC_PRICE_OUTPUT_PER_MTOK; do
    set -- --env "$v" "$@"
done
# The cap and the estimate of a real-model run (src/real.rs), its workers' model (src/cli.rs):
for v in E2E_MAX_REQUESTS E2E_PRICE_IN_PER_MTOK E2E_PRICE_OUT_PER_MTOK E2E_WORKER_MODEL; do
    set -- --env "$v" "$@"
done
# Read by the harness and NOT passed: E2E_APP_TAURI_BIN, DISPLAY, XAUTHORITY and XDG_RUNTIME_DIR
# (src/lib.rs: the window test; no display is in the container), E2E_WEBUI (src/cli.rs: its page
# would be on the container's own 127.0.0.1), CARGO_TARGET_DIR (nothing is built). E2E_PODMAN
# (src/remote.rs) names no file below: this machine's podman is in /usr, and the ssh twins must
# skip instead of trying to start a container in here.

# ── the run ─────────────────────────────────────────────────────────────────
# A Ctrl-C (or a TERM, or a closed terminal) asks the program to stop: it stops its tests, which
# takes it some 12 s, and exits 130. It is killed after 30 s.
code=127
stopped=
signal=
on_signal() {
    signal=$1
    stopped=1
    [ -n "$client" ] || return 0
    podman stop --time 30 "$name" >/dev/null 2>&1 || kill "$client" 2>/dev/null || :
}
trap 'on_signal 130' INT
trap 'on_signal 143' TERM
trap 'on_signal 129' HUP

# tmpfs is noexec unless told otherwise, and tests run programs they put there. No label: a
# relabel would change the files of this machine. No log: the program writes its own.
memory=rw,exec,nosuid,nodev,mode=1777
podman run --rm --name "$name" --log-driver none \
    --userns keep-id --read-only --security-opt label=disable \
    --http-proxy=false --pids-limit=-1 --shm-size 2g \
    --tmpfs "/tmp:$memory" --tmpfs "$home:$memory" \
    --volume "$program:/fantastic-team-e2e:ro" \
    --env E2E_ARTIFACTS=/artifacts --env E2E_PODMAN=/no-podman-in-here \
    --env "HOME=$home" --env LANG=C.UTF-8 --env SHELL=/bin/bash \
    --env PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
    --workdir "$REPO/e2e" --rootfs "$@" </dev/null & # the options go on, then the root and the program
client=$!
[ -z "$signal" ] || on_signal "$signal"

# A signal ends the wait early, not the run: wait again for the program's own exit code (127
# here is a client already waited for).
while :; do
    stopped=
    got=0
    wait "$client" || got=$?
    [ "$got" = 127 ] || code=$got
    [ -n "$stopped" ] || break
done
# a run that was stopped is never a pass
if [ -n "$signal" ] && [ "$code" = 0 ]; then code=$signal; fi
exit "$code"
