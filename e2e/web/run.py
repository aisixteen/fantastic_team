#!/usr/bin/env python3
"""The e2e launcher of the WEB WAVE's tests (the `ui` and `app` groups), until they move to the Rust
harness with the new web UI. Every other team e2e test is Rust: `e2e/` (`fantastic-team-e2e`, on base's
harness).

    python3 e2e/web/run.py --only-free            every ui/app test (no network, no key)
    python3 e2e/web/run.py --only ui/sidebar_renders
    python3 e2e/web/run.py --bin PATH ...         use a built binary instead of building
    python3 e2e/web/run.py --list

A test is a folder `e2e/web/tests/<group>/<id>/` with `test.yaml` (`costs`, `timeout`, `plug`), a plug's
input (`script.json` for the scripted plug) and `probe.py`, whose `run(ctx)` returns the exit code of its
`Verdict`. The fleets are `e2e/fleets/`. Runs live under `e2e/web/runs/<stamp>/<group>/<id>/`.
"""

from __future__ import annotations

import argparse
import importlib.util
import json
import os
import re
import secrets
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
import traceback
import urllib.error
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))  # the repo: this harness is e2e/web/
sys.path.insert(0, HERE)

from backends import PLUGS, available, provides_vars, why_not  # noqa: E402
from helpers import forge as forge_mod  # noqa: E402
from helpers import lanes as lanes_mod  # noqa: E402
from helpers import stock as stock_mod  # noqa: E402
from helpers import team as team_mod  # noqa: E402
from helpers.verdict import Skip, Verdict  # noqa: E402

# --- tests -------------------------------------------------------------------
def read_meta(path: str) -> dict:
    """test.yaml is flat `key: value` lines."""
    meta: dict = {}
    with open(path) as f:
        for line in f:
            k, sep, v = line.partition(":")
            v = v.strip()
            if sep and k.strip() and not k.lstrip().startswith("#"):
                # a quoted value keeps its `#` (`muted: "#616: reason"`); an unquoted one ends at a comment
                meta[k.strip()] = v[1:v.rfind('"')] if v.startswith('"') and v.rfind('"') > 0 else v.split("#", 1)[0].strip()
    return meta


def discover() -> list[dict]:
    """Every folder under tests/ with a test.yaml. Its name is its path under tests/
    (`task/one_issue_to_draft_pr`, `turns/task/worker_finishes_small_spec`)."""
    out = []
    base = os.path.join(HERE, "tests")
    for dirpath, dirs, files in os.walk(base):
        dirs.sort()
        if "test.yaml" in files:
            meta = read_meta(os.path.join(dirpath, "test.yaml"))
            name = os.path.relpath(dirpath, base).replace(os.sep, "/")
            out.append({"name": name, "dir": dirpath,
                        "costs": meta.get("costs", "free"),
                        "timeout": int(meta.get("timeout", "180")),
                        "plug": plug_of(meta),
                        "serial": lanes_mod.is_serial(meta.get("serial", "false")),
                        "duration": int(meta.get("duration", "0")),  # seconds, a hint: longest first in the pool
                        "muted": meta.get("muted", ""),  # `#<issue>: <reason>`: the runner reports SKIP and runs nothing
                        "declared_plug": meta.get("plug", "scripted"),
                        # the fleet layers (`fleet`, and `fleet_<name>` for a second team folder): names, space-separated
                        **{k: v for k, v in meta.items() if k == "fleet" or k.startswith("fleet_")}})
    return sorted(out, key=lambda t: t["name"])


#: The plugs `BACKEND` may name for the gpu tests.
BACKENDS = ("vllm", "anthropic", "openai")


def plug_of(meta: dict) -> str:
    """A test's plug: its test.yaml's, except that a model test (costs gpu) takes `BACKEND`
    when set (`vllm`, `anthropic` or `openai`), as fantastic picks its backend. A free test never does."""
    plug = meta.get("plug", "scripted")
    backend = os.environ.get("BACKEND")
    if backend and meta.get("costs") == "gpu":
        if backend not in BACKENDS:
            raise SystemExit(f"BACKEND must be one of {' | '.join(BACKENDS)}, got {backend!r}")
        return backend
    return plug


def pick(tests: list[dict], only=(), only_free=False, only_turns=False, only_gpu=False) -> list[dict]:
    """The tests a command line selects. --only-free never selects a turns or gpu test."""
    if only:
        tests = [t for t in tests if t["name"] in only]
    if only_free:
        tests = [t for t in tests if t["costs"] == "free"]
    if only_turns:
        tests = [t for t in tests if t["costs"] == "turns"]
    if only_gpu:
        tests = [t for t in tests if t["costs"] == "gpu"]
    return tests


def collect_probe(test_dir: str) -> tuple[bool, str]:
    """Import a probe without starting anything: it must define `run`."""
    path = os.path.join(test_dir, "probe.py")
    try:
        spec = importlib.util.spec_from_file_location("collect_" + os.path.basename(test_dir), path)
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
    except Exception as e:  # a probe that does not import is not collected
        return False, f"import failed: {e}"
    if not callable(getattr(mod, "run", None)):
        return False, "probe.py defines no run(ctx)"
    return True, "run(ctx) defined"


class Ctx:
    """What a probe gets: the plug, the fake forge, the team, the run dir."""

    def __init__(self, test: dict, run_dir: str, binary: str, model, forge) -> None:
        self.test, self.dir, self.run_dir = test, test["dir"], run_dir
        self.model, self.forge, self.binary = model, forge, binary
        self.vars: dict = {}
        self.team: team_mod.Team | None = None
        self.secrets: dict = {}
        self.lead = "lead"  # the lead the fleet lays, under a fixed id
        self.work = run_dir

    def boot_team(self, env_extra: dict[str, str] | None = None, **kw) -> team_mod.Team:
        """Start the stock team (`helpers/stock.py`): fantastic's CLI in the run folder on the fleet
        the test's `test.yaml` names (`fleet:`); `cards=True` copies the repo's bundles first."""
        return stock_mod.boot(self, env_extra, **kw)


class Timeout(Exception):
    pass


def run_test(test: dict, binary: str, stamp_dir: str) -> str:
    """Run one test. Returns `PASS`, `FAIL` or `SKIP` (a probe raised `Skip`)."""
    name = test["name"]
    run_dir = os.path.join(stamp_dir, *name.split("/"))
    os.makedirs(run_dir)
    print(f"\n=== {name}  (costs: {test['costs']}, plug: {test['plug']})\n    run dir: {run_dir}")
    forge = model = ctx = None
    ok = False
    skipped = None
    try:
        bare = forge_mod.make_bare(os.path.join(run_dir, "forge"))
        forge_mod.seed_clone(bare, os.path.join(run_dir, "clone"))
        forge = forge_mod.Forge(os.path.join(run_dir, "forge")).start()
        variables = {"run_dir": run_dir, "forge_url": forge.url, "forge_host": forge.host}
        model = PLUGS[test["plug"]](test["dir"], variables)
        variables.update(provides_vars(model))  # model_name, and the provider's fields for the fleet files
        default = model.ai_record().get("model")
        variables["worker_model"] = cli_mod.worker_model() or default
        variables["models"] = json.dumps(list(dict.fromkeys(m for m in (default, cli_mod.worker_model()) if m)))
        model.start()
        ctx = Ctx(test, run_dir, binary, model, forge)
        ctx.vars = dict(variables, model_endpoint=model.endpoint, model_host=model.host)
        spec = importlib.util.spec_from_file_location("probe_" + name.replace("/", "_"),
                                                      os.path.join(test["dir"], "probe.py"))
        probe = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(probe)

        def on_alarm(*_):
            raise Timeout(f"{name} ran past its {test['timeout']}s timeout")

        signal.signal(signal.SIGALRM, on_alarm)
        signal.alarm(test["timeout"])
        try:
            ok = probe.run(ctx) == 0
        finally:
            signal.alarm(0)
    except Skip as e:  # a resource this machine lacks: not a failure
        skipped = e.reason
    except Exception:  # a probe that raises is a failed test, with its trace
        traceback.print_exc()
    finally:
        if ctx and ctx.team:
            if hasattr(model, "finish"):  # a plug that polls the agents' usage reads it before they go
                model.finish(ctx.team)
            code = ctx.team.stop()
            print(f"  team stopped (exit {code})")
            if not ok and skipped is None:
                print("  --- team log (tail) ---\n" + ctx.team.log()[-3000:])
        for s in (model, forge):
            if s:
                s.stop()
    if skipped is not None:
        print(f"SKIP {name} ({skipped})")
        return "SKIP"
    print(f"--- {name}: {'PASS' if ok else 'FAIL'}")
    return "PASS" if ok else "FAIL"


def summary(results: dict) -> int:
    """The exit code of a run: non-zero when any test FAILed; a SKIP never fails it."""
    return 1 if any(r == "FAIL" for r in results.values()) else 0


def build() -> str:
    print("building fantastic_team and fantastic_team_app ...", flush=True)
    for cmd in (["-p", "fantastic-team", "--bin", "fantastic_team"],
                ["-p", "fantastic-team-app", "--bin", "fantastic_team_app"]):
        if subprocess.run(["cargo", "build", *cmd], cwd=ROOT).returncode != 0:
            sys.exit("cargo build failed")
    meta = subprocess.run(["cargo", "metadata", "--format-version", "1", "--no-deps"], cwd=ROOT,
                          capture_output=True, text=True, check=True).stdout
    return os.path.join(json.loads(meta)["target_directory"], "debug", "fantastic_team")


def dry_run(tests: list[dict]) -> int:
    """Print each test and whether its probe collects. Starts nothing."""
    bad = 0
    for t in tests:
        ok, detail = collect_probe(t["dir"])
        why = why_not(t["plug"])
        note = f"  (would SKIP: {lanes_mod.muted_line(t)})" if t["muted"] else "" if why is None else f"  (would SKIP: {why})"
        print(f"{'COLLECT' if ok else 'FAIL'} {t['name']}  (costs: {t['costs']}, plug: {t['plug']})"
              f"{note}  {detail}")
        bad += not ok
    print(f"{len(tests) - bad}/{len(tests)} probes collect")
    return 1 if bad else 0


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    ap.add_argument("--only-free", action="store_true", help="run only tests whose costs is free")
    ap.add_argument("--only-turns", action="store_true",
                    help="run only tests whose costs is turns (a real model; by hand, never CI)")
    ap.add_argument("--only-gpu", action="store_true",
                    help="run only tests whose costs is gpu (a vLLM server; by hand, never CI)")
    ap.add_argument("--dry-run", action="store_true",
                    help="discover the selected tests and collect their probes; start nothing")
    ap.add_argument("--only", action="append", default=[], metavar="GROUP/ID")
    ap.add_argument("--bin", help="a built fantastic_team (default: cargo build)")
    ap.add_argument("--list", action="store_true")
    ap.add_argument("--lanes", type=int, default=1, metavar="N",
                    help="run N scenarios at a time (default 1); `serial: true` ones run alone after the pool")
    ap.add_argument("--child", metavar="GROUP/ID", help=argparse.SUPPRESS)  # one scenario of a lane
    ap.add_argument("--stamp-dir", help=argparse.SUPPRESS)
    a = ap.parse_args()
    if a.lanes < 1:
        sys.exit("--lanes must be at least 1")

    if a.child:  # a lane's child: the parent did the checks, the selftest and the build
        t = next((t for t in discover() if t["name"] == a.child), None)
        if t is None or not a.bin or not a.stamp_dir:
            sys.exit("--child needs an existing GROUP/ID, --bin and --stamp-dir")
        return lanes_mod.CHILD_EXIT[run_test(t, os.path.abspath(a.bin), a.stamp_dir)]
    tests = discover()
    if a.only:
        missing = set(a.only) - {t["name"] for t in tests}
        if missing:
            sys.exit(f"no such test: {', '.join(sorted(missing))}")
    tests = pick(tests, a.only, a.only_free, a.only_turns, a.only_gpu)
    if a.list:
        for t in tests:
            print(f"{t['name']}\t{t['costs']}\t{t['plug']}")
        return 0
    if not tests:
        sys.exit("no tests selected")
    if a.dry_run:
        return dry_run(tests)
    for t in tests:
        if not available(t["plug"]):
            print(f"SKIP {t['name']} ({why_not(t['plug'])})")
    muted = {t["name"]: lanes_mod.muted_line(t) for t in tests if t["muted"]}
    for line in muted.values():
        print(f"SKIP {line}")
    tests = [t for t in tests if available(t["plug"]) and not t["muted"]]
    if not tests:
        print("nothing to run")
        return 0
    if shutil.which("git") is None:
        sys.exit("git is required")
    if not shutil.which("openssl"):
        print("openssl is absent: the tests need it to make a throwaway app key; skipping them")
        return 0
    binary = os.path.abspath(a.bin) if a.bin else build()
    stamp_dir = os.path.join(HERE, "runs", time.strftime("%Y%m%d-%H%M%S"))
    if a.lanes == 1:
        results = lanes_mod.schedule(tests, 1, lambda t: run_test(t, binary, stamp_dir))
    else:
        os.makedirs(stamp_dir, exist_ok=True)
        print(f"{len(tests)} scenarios, {a.lanes} lanes; logs in {os.path.join(stamp_dir, '_logs')}", flush=True)
        results = lanes_mod.schedule(
            tests, a.lanes, lambda t: lanes_mod.run_child(os.path.abspath(__file__), t, binary, stamp_dir),
            on_done=lambda t, r: print(f"{r}  {t['name']}", flush=True))
    print("\n" + "\n".join(f"{r}  {n}" for n, r in results.items()))
    if muted:
        print(f"\n{len(muted)} muted (counted with the skips):\n" + "\n".join(f"SKIP  {l}" for l in muted.values()))
    if a.lanes > 1:
        print(lanes_mod.failing_tails(results, stamp_dir), end="")
    return summary(results)


if __name__ == "__main__":
    sys.exit(main())
