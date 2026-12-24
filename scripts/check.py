#!/usr/bin/env python3
"""Runs the checks of this repository. CONTRIBUTING.md says when to use which command.

check.py affected   only the suites that the changes since the merge base with `staging` can affect
check.py all        every suite, no matter what changed

Only the tests against Legacy PHP follow the same rule in both: they run when the PHP test suite
itself changed.
"""
import argparse
import json
import os
import posixpath
import re
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LOGS = ROOT / "target" / "check"
PLAYWRIGHT_IMAGE = re.search(r"image: (\S*/playwright:\S+)", (ROOT / "e2e/docker-compose.e2e.yml").read_text())[1]

# --- What to run ---

# Suites in the order in which they start. The two lanes run side by side: the first uses Cargo on
# this computer, the second Docker. {args} is filled with test files, {image} is "dev" or "parallel".
LANES = [
    {
        "tool-tests": "python3 -m unittest discover -s scripts",
        "fmt": "cargo fmt --all -- --check",
        "clippy": "cargo clippy --workspace --all-targets -- -D warnings",
        "clippy-web": "cargo clippy --target wasm32-unknown-unknown -p koillection-web -- -D warnings",
        "unit": "cargo test --workspace",
        "unit-web": "cargo test -p koillection-web",
    },
    {
        "typecheck": "just e2e-typecheck",
        "e2e": "just test-rust-{image}",
        "e2e-files": "just test-rust-{image} {args}",
        "nix": "just nix-check",
        "mysql": "just test-mysql-migration",
        # A project of its own, because this test deletes the data of its stack. Without the INT trap,
        # the Bash of macOS skips the EXIT trap after Ctrl+C.
        "drop-in": "export COMPOSE_PROJECT_NAME=koi-drop-in; trap 'exit 130' INT; "
                   "trap 'docker compose -f e2e/docker-compose.e2e.yml --profile \"*\" down -v' EXIT; "
                   "just test-drop-in",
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
# Changes to the PHP test suite are found separately, see php_suite().
RULES = [
    ("documentation", r"docs/.*|[^/]+\.md", set()),
    ("dependencies", r"Cargo\.lock|(.*/)?Cargo\.toml", FULL),
    ("migrations", r"migrations/.*", FULL),
    ("Docker image", r"Dockerfile|\.dockerignore|docker/.*", FULL),
    ("the check tool and the recipes", r"scripts/.*|justfile", FULL),
    ("Nix", r"flake\.(nix|lock)|nix/.*", {"nix"}),
    ("server tests", r"crates/server/tests/.*\.rs", {"unit"}),
    ("MySQL migration and server start",
     r"crates/server/src/(main|config|db|state|cli/mod|cli/migrate_from_mysql)\.rs",
     {"unit", "e2e", "drop-in", "mysql"}),
    ("server code", r"crates/server/src/.*\.rs", {"unit", "e2e", "drop-in"}),
    ("shared code", r"crates/shared/.*\.rs", {"unit", "e2e", "drop-in"}),
    ("web code", r"crates/web/(.*\.rs|styles\.css)", {"unit-web", "e2e"}),
    ("E2E test file", r"e2e/tests/.*\.spec\.ts", {"typecheck", "e2e-files"}),
    ("E2E fixtures and adapters", r"e2e/(fixtures|adapters)/.*\.ts", {"typecheck", "e2e"}),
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


def decide(paths, php_paths=(), everything=False):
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
    for path in sorted(set(paths) & set(php_paths)):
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


# --- The PHP test suite ---


def imports(path, read):
    """The e2e/ files that `path` imports, directly or through other files."""
    found, todo = set(), [path]
    while todo:
        current = todo.pop()
        for target in re.findall(r"""(?:from|import)\s+['"](\.[^'"]+)['"]""", read(current)):
            target = posixpath.normpath(posixpath.join(posixpath.dirname(current), target))
            for candidate in (target + ".ts", target + "/index.ts"):
                if candidate not in found and read(candidate):
                    found.add(candidate)
                    todo.append(candidate)
    return found


def php_suite(tests, read):
    """The test files with PHP tests, the fixtures that they import, and the PHP adapter."""
    fixtures = {f for test in tests for f in imports(test, read) if f.startswith("e2e/fixtures/")}
    return set(tests) | fixtures | {"e2e/adapters/legacy-php.ts"}


def php_paths(revisions):
    """The files of the PHP test suite in all `revisions` together; None is the working tree."""
    paths = set()
    for revision in revisions:
        with tempfile.TemporaryDirectory(prefix="koi-check-", dir=LOGS) as folder:
            root = ROOT
            if revision:
                root = Path(folder)
                archive = subprocess.run(["git", "archive", revision, "e2e"], cwd=ROOT, check=True, capture_output=True)
                subprocess.run(["tar", "-x", "-C", folder], input=archive.stdout, check=True)

            def read(path):
                file = root / path
                return file.read_text() if file.is_file() else ""

            paths |= php_suite(list_php_tests(root / "e2e"), read)
    return paths


def list_php_tests(folder):
    # The packages are always those of the working tree, also for an older revision
    for parent in (folder, ROOT / "e2e"):
        (parent / "node_modules").mkdir(exist_ok=True)
    packages = "koillection_e2e_node_modules"
    result = subprocess.run(
        ["docker", "run", "--rm", "-e", "TARGET=legacy-php", "-w", "/work",
         "-v", f"{folder}:/work", "-v", f"{packages}:/work/node_modules",
         "-v", f"{ROOT}/e2e:/current", "-v", f"{packages}:/current/node_modules", PLAYWRIGHT_IMAGE,
         "sh", "-c", "/current/scripts/install.sh >&2 && npx playwright test --list --reporter=json"],
        capture_output=True, text=True)
    if result.returncode:
        sys.exit(f"Could not list the PHP tests:\n{result.stderr}{result.stdout}")
    return {f"e2e/tests/{suite['file']}" for suite in json.loads(result.stdout)["suites"]}


# --- Running ---


def describe(suite, reasons):
    parts = []
    for reason, paths in reasons.items():
        more = f" and {len(paths) - 3} more" if len(paths) > 3 else ""
        parts.append(reason + (f" ({', '.join(paths[:3])}{more})" if paths else ""))
    return f"  run   {suite:<11} {'; '.join(parts)}"


def run(plan, image, args):
    failed = []
    stopped = threading.Event()

    def run_lane(lane):
        for suite, command in lane.items():
            if suite not in plan or stopped.is_set():
                continue
            log = LOGS / f"{suite}.log"
            start = time.monotonic()
            with log.open("w") as output:
                code = subprocess.run(
                    ["bash", "-euo", "pipefail", "-c", command.format(image=image, args=" ".join(args))],
                    cwd=ROOT, stdin=subprocess.DEVNULL, stdout=output, stderr=subprocess.STDOUT).returncode
            if code:
                failed.append(suite)
                tail = "\n".join(log.read_text(errors="replace").splitlines()[-40:])
                print(f"FAILED {suite}, end of {log.relative_to(ROOT)}:\n{tail}", flush=True)
            else:
                print(f"passed {suite} in {time.monotonic() - start:.0f} s", flush=True)

    threads = [threading.Thread(target=run_lane, args=(lane,)) for lane in LANES]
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
    php = set()
    if any(re.match(r"e2e/(tests|fixtures|adapters)/", path) for path in changed):
        php = php_paths([base, options.head])
    plan = decide(changed, php, everything=options.mode == "all")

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
    failed = run(plan, "parallel" if options.mode == "all" else "dev", [f.removeprefix("e2e/") for f in files])
    if failed:
        sys.exit(f"Failed: {', '.join(failed)}")
    print("All selected suites passed" if options.mode == "affected" else "The full run passed")


if __name__ == "__main__":
    main()
