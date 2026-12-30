#!/usr/bin/env python3
"""Runs the checks of this repository. CONTRIBUTING.md says when to use which command.

check.py affected   only the suites that the changes since the merge base with `staging` can affect
check.py all        every suite, no matter what changed

Only the tests against Legacy PHP follow the same rule in both: they run when the PHP test suite
itself changed.
"""
import argparse
import os
import re
import shutil
import subprocess
import sys
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LOGS = ROOT / "target" / "check"

# --- What to run ---

# Suites in the order in which they start. The two lanes run side by side: the first uses Cargo on
# this computer, the second Docker. {args} is filled with test files, {build} is the variant of the
# Docker image (see BUILD in the Dockerfile): "release" in the full run, otherwise "dev".
# {step} records the suite in the task tracker. The recipes of the E2E tests do that themselves.
LANES = [
    {
        "tool-tests": "{step} python3 -m unittest discover -s scripts",
        "fmt": "{step} cargo fmt --all -- --check",
        "clippy": "{step} cargo clippy --workspace --all-targets -- -D warnings",
        "clippy-web": "{step} cargo clippy --target wasm32-unknown-unknown -p koillection-web -- -D warnings",
        "unit": "{step} cargo nextest run --workspace --no-fail-fast",
        "unit-web": "{step} cargo nextest run -p koillection-web --no-fail-fast",
    },
    {
        "typecheck": "{step} just e2e-typecheck",
        "e2e": "just test-rust-{recipe}",
        "e2e-files": "just test-rust-{recipe} {args}",
        "nix": "{step} just nix-check",
        "mysql": "{step} just test-mysql-migration {build}",
        # A project of its own, because this test deletes the data of its stack. Without the INT trap,
        # the Bash of macOS skips the EXIT trap after Ctrl+C.
        "drop-in": "export COMPOSE_PROJECT_NAME=koi-drop-in; trap 'exit 130' INT; "
                   "trap 'docker compose -f e2e/docker-compose.e2e.yml --profile \"*\" down -v' EXIT; "
                   "{step} just test-drop-in {build}",
        "php": "just test-php",
    },
]
SUITES = [suite for lane in LANES for suite in lane]
ALWAYS = {"tool-tests", "fmt", "clippy", "clippy-web"}
# A suite that includes another one
INCLUDES = {"unit": "unit-web", "e2e": "e2e-files"}
FULL = set(SUITES) - {"php"} - set(INCLUDES.values())

# --- Which paths need which suites ---

# The first rule that matches a path counts. A path without a rule needs the full suite.
# Changes to the PHP test suite also run `php`, in addition to the rule.
PHP_SUITE = r"e2e/(tests|fixtures)/shared/.*|e2e/adapters/legacy-php\.ts"
RULES = [
    ("documentation", r"docs/.*|[^/]+\.md|\.task-tracker\.toml", set()),
    # Without `nix`, which would compile all dependencies again. Only the full run finds problems there.
    ("dependencies", r"Cargo\.lock|(.*/)?Cargo\.toml", FULL - {"nix"}),
    ("migrations", r"migrations/.*", FULL),
    ("Docker image", r"Dockerfile|\.dockerignore|docker/.*", FULL),
    ("the check tool and the recipes", r"scripts/.*|justfile", FULL),
    ("Nix", r"flake\.(nix|lock)|nix/.*", {"nix"}),
    ("server tests", r"crates/server/tests/.*\.rs", {"unit"}),
    ("MySQL migration and server start",
     r"crates/server/src/(main|config|db|state|cli/mod|cli/migrate_from_mysql)\.rs",
     {"unit", "e2e", "drop-in", "mysql"}),
    ("server code", r"crates/server/src/.*\.rs", {"unit", "e2e", "drop-in"}),
    ("published website", r"crates/server/src/.*\.(css|js)", {"unit", "e2e", "drop-in"}),
    # Part of the web app and of the server
    ("fonts", r"crates/web/fonts/.*", {"unit", "e2e", "drop-in"}),
    ("shared code", r"crates/shared/.*\.rs", {"unit", "e2e", "drop-in"}),
    # A test of the server compares them with those of the published website
    ("colours", r"crates/web/styles/tokens\.css", {"unit", "e2e"}),
    # A test of the tools compares them with those that the E2E tests visit
    ("addresses of the pages", r"crates/web/src/router\.rs", {"tool-tests", "unit-web", "e2e"}),
    ("web code", r"crates/web/.*\.(rs|css)", {"unit-web", "e2e"}),
    ("E2E test file", r"e2e/tests/.*\.spec\.ts", {"typecheck", "e2e-files"}),
    ("E2E snapshots", r"e2e/tests/.*\.spec\.ts-snapshots/.*", {"e2e"}),
    ("E2E fixtures and adapters", r"e2e/(fixtures|adapters)/.*\.ts", {"typecheck", "e2e"}),
    ("mock provider of the E2E tests", r"e2e/mock-oidc/.*", {"e2e"}),
    ("parallel E2E run", r"e2e/scripts/test-parallel\.sh|e2e/docker-compose\.parallel\.yml", {"e2e"}),
    ("drop-in test", r"e2e/scripts/test-drop-in\.sh", {"drop-in"}),
    ("MySQL migration test", r"e2e/scripts/test-mysql-migration\.sh", {"mysql"}),
    ("E2E setup", r"e2e/.*", FULL),
]


def rule_for(path):
    for name, pattern, suites in RULES:
        if re.fullmatch(pattern, path):
            return name, suites
    return "no rule for this path", FULL


def decide(paths, everything=False):
    """Returns {suite: {reason: [paths]}} for the suites to run."""
    reasons = {}

    def add(suite, reason, path=None):
        reasons.setdefault(suite, {}).setdefault(reason, []).extend([path] if path else [])

    if everything:
        for suite in FULL:
            add(suite, "full run")
    elif paths:
        for suite in ALWAYS:
            add(suite, "always")
        for path in sorted(paths):
            name, suites = rule_for(path)
            for suite in suites - ALWAYS:
                add(suite, name, path)
    for path in sorted(paths):
        if re.fullmatch(PHP_SUITE, path):
            add("php", "PHP test suite", path)
    for larger, smaller in INCLUDES.items():
        if larger in reasons:
            reasons.pop(smaller, None)
    return {suite: reasons[suite] for suite in SUITES if suite in reasons}


# --- What changed ---


def git(*args, cwd=ROOT):
    return subprocess.run(["git", *args], cwd=cwd, check=True, capture_output=True, text=True).stdout


def changed_paths(base, head=None, cwd=ROOT):
    """All paths that differ from `base`: in the working tree with new files, or in the commit `head`.
    A renamed file counts with its old and its new path."""
    diff = git("diff", "--name-only", "--no-renames", "-z", base, *([head] if head else []), cwd=cwd)
    new = "" if head else git("ls-files", "--others", "--exclude-standard", "-z", cwd=cwd)
    return {path for path in (diff + new).split("\0") if path}


# --- Running ---


def describe(suite, reasons):
    parts = []
    for reason, paths in reasons.items():
        more = f" and {len(paths) - 3} more" if len(paths) > 3 else ""
        parts.append(reason + (f" ({', '.join(paths[:3])}{more})" if paths else ""))
    return f"  run   {suite:<11} {'; '.join(parts)}"


def shell_command(suite, command, build="release", args=()):
    """Fills the placeholders. Without the task tracker, the command runs as it is."""
    step = f"task-tracker step --name {suite} --" if shutil.which("task-tracker") else ""
    recipe = {"release": "parallel", "dev": "dev"}[build]
    return command.format(step=step, build=build, recipe=recipe, args=" ".join(args)).strip()


def run(plan, build, args):
    failed = []
    stopped = threading.Event()
    # The E2E tests start when this file is gone. Next to a build of all crates they would be so slow
    # that they run into their time limits. Until then, their images and stacks can get ready.
    cargo_runs = LOGS / "cargo-runs"
    cargo_runs.touch()
    environment = {**os.environ, "E2E_WAIT_WHILE_EXISTS": str(cargo_runs)}

    def run_cargo_lane():
        try:
            run_lane(LANES[0])
        finally:
            cargo_runs.unlink()

    def run_lane(lane):
        for suite, command in lane.items():
            if suite not in plan or stopped.is_set():
                continue
            log = LOGS / f"{suite}.log"
            start = time.monotonic()
            with log.open("w") as output:
                code = subprocess.run(
                    ["bash", "-euo", "pipefail", "-c", shell_command(suite, command, build, args)],
                    cwd=ROOT, env=environment, stdin=subprocess.DEVNULL, stdout=output, stderr=subprocess.STDOUT).returncode
            if code:
                failed.append(suite)
                tail = "\n".join(log.read_text(errors="replace").splitlines()[-40:])
                print(f"FAILED {suite}, end of {log.relative_to(ROOT)}:\n{tail}", flush=True)
            else:
                print(f"passed {suite} in {time.monotonic() - start:.0f} s", flush=True)

    threads = [threading.Thread(target=run_cargo_lane)]
    threads += [threading.Thread(target=run_lane, args=(lane,)) for lane in LANES[1:]]
    for thread in threads:
        thread.start()
    try:
        for thread in threads:
            thread.join()
    except KeyboardInterrupt:
        # Ctrl+C also ends the running suites, which then clean up. Do not start the next ones.
        stopped.set()
        for thread in threads:
            thread.join()
        sys.exit("Interrupted")
    return failed


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("mode", choices=["affected", "all"])
    parser.add_argument("--dry-run", action="store_true", help="only print the decision")
    parser.add_argument("--base", default="staging", help="branch or commit to compare with (default: staging)")
    parser.add_argument("--head", help="look at this commit instead of the working tree; only prints the decision")
    options = parser.parse_args()
    LOGS.mkdir(parents=True, exist_ok=True)

    base = git("merge-base", options.base, options.head or "HEAD").strip()
    changed = changed_paths(base, options.head)
    plan = decide(changed, everything=options.mode == "all")

    print(f"{len(changed)} changed files since {base[:7]}")
    for suite in SUITES:
        if suite in plan:
            print(describe(suite, plan[suite]))
        elif INCLUDES.get(suite) not in plan and suite not in INCLUDES.values():
            print(f"  skip  {suite}")
    if options.dry_run or options.head or not plan:
        return
    sys.stdout.flush()

    # Deleted test files cannot run
    files = [path for path in plan.get("e2e-files", {}).get("E2E test file", []) if (ROOT / path).exists()]
    if "e2e-files" in plan and not files:
        del plan["e2e-files"]
    failed = run(plan, "release" if options.mode == "all" else "dev", [f.removeprefix("e2e/") for f in files])
    if failed:
        sys.exit(f"Failed: {', '.join(failed)}")
    print("All selected suites passed" if options.mode == "affected" else "The full run passed")


if __name__ == "__main__":
    main()
