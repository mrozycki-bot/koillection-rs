import os
import re
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import check

# What every change runs
ALWAYS = {"tool-tests", "fmt", "clippy", "clippy-web"}
FULL = ALWAYS | {"unit", "typecheck", "e2e", "nix", "mysql", "drop-in"}


def suites(*paths):
    return set(check.decide(set(paths)))


class Rules(unittest.TestCase):
    def test_every_rule(self):
        server = {"unit", "e2e", "drop-in"}
        cases = {
            "README.md": set(),
            "docs/implementation_plan.md": set(),
            ".task-tracker.toml": set(),
            "Cargo.lock": FULL - {"nix"},
            "Cargo.toml": FULL - {"nix"},
            "crates/server/Cargo.toml": FULL - {"nix"},
            "migrations/0001_initial_schema.sql": FULL,
            "Dockerfile": FULL,
            ".dockerignore": FULL,
            "docker/entrypoint.sh": FULL,
            "justfile": FULL,
            "scripts/check.py": FULL,
            "flake.nix": {"nix"},
            "nix/module.nix": {"nix"},
            "crates/server/tests/password_rule.rs": {"unit"},
            "crates/server/src/main.rs": server | {"mysql"},
            "crates/server/src/db.rs": server | {"mysql"},
            "crates/server/src/cli/migrate_from_mysql.rs": server | {"mysql"},
            "crates/server/src/routes/items.rs": server,
            "crates/shared/src/dto/item.rs": server,
            "crates/web/src/pages/login.rs": {"unit-web", "e2e"},
            "crates/web/src/router.rs": {"tool-tests", "unit-web", "e2e"},
            "crates/web/styles.css": {"unit-web", "e2e"},
            "crates/web/styles/tokens.css": {"unit", "e2e"},
            "crates/web/fonts/figtree.woff2": {"unit", "e2e", "drop-in"},
            "crates/server/src/services/github_pages/site/app.js": {"unit", "e2e", "drop-in"},
            "crates/server/src/services/github_pages/site/style.css": {"unit", "e2e", "drop-in"},
            "e2e/tests/rust/api/features.spec.ts": {"typecheck", "e2e-files"},
            "e2e/tests/shared/api/features.spec.ts": {"typecheck", "e2e-files", "php"},
            "e2e/tests/rust/api/shared-answers.spec.ts-snapshots/member-api-linux.txt": {"e2e"},
            "e2e/fixtures/rust/db.ts": {"typecheck", "e2e"},
            "e2e/fixtures/shared/db.ts": {"typecheck", "e2e", "php"},
            "e2e/adapters/legacy-php.ts": {"typecheck", "e2e", "php"},
            "e2e/adapters/yew-spa.ts": {"typecheck", "e2e"},
            "e2e/mock-oidc/server.mjs": {"e2e"},
            "e2e/scripts/test-parallel.sh": {"e2e"},
            "e2e/docker-compose.parallel.yml": {"e2e"},
            "e2e/scripts/test-drop-in.sh": {"drop-in"},
            "e2e/scripts/test-mysql-migration.sh": {"mysql"},
            "e2e/docker-compose.e2e.yml": FULL,
            "e2e/playwright.config.ts": FULL,
            "e2e/package-lock.json": FULL,
            "e2e/git-server/Dockerfile": FULL,
        }
        for path, expected in cases.items():
            with self.subTest(path):
                self.assertEqual(suites(path), ALWAYS | expected)
        used = {check.rule_for(path)[0] for path in cases}
        self.assertEqual(used, {name for name, _, _ in check.RULES}, "every rule has a case")

    def test_unknown_paths_run_the_full_suite(self):
        for path in ("rust-toolchain.toml", "crates/web/index.html", "crates/web/logo.svg", "crates/new/src/lib.rs"):
            with self.subTest(path):
                self.assertEqual(suites(path), FULL)

    def test_dependencies_do_not_hide_a_change_to_nix(self):
        self.assertNotIn("nix", suites("Cargo.lock", "crates/web/Cargo.toml", "crates/web/src/app.rs"))
        self.assertIn("nix", suites("Cargo.lock", "flake.nix"))

    def test_no_change_runs_nothing(self):
        self.assertEqual(suites(), set())

    def test_larger_suites_replace_the_smaller_ones(self):
        both = suites("crates/web/src/app.rs", "crates/server/src/lib.rs", "e2e/tests/rust/ui/features.spec.ts")
        self.assertEqual(both, ALWAYS | {"unit", "e2e", "drop-in", "typecheck"})

    def test_full_run_does_not_select(self):
        self.assertEqual(set(check.decide({"README.md"}, everything=True)), FULL)
        self.assertEqual(set(check.decide(set(), everything=True)), FULL)


class PhpTests(unittest.TestCase):
    def test_changes_to_the_php_suite_run_it(self):
        for path in ("e2e/tests/shared/api/features.spec.ts", "e2e/fixtures/shared/db.ts", "e2e/adapters/legacy-php.ts"):
            with self.subTest(path):
                self.assertIn("php", suites(path))
                self.assertIn("php", check.decide({path}, everything=True))

    def test_other_changes_do_not(self):
        for path in ("e2e/tests/rust/api/features.spec.ts", "e2e/fixtures/rust/db.ts", "e2e/adapters/yew-spa.ts",
                     "crates/server/src/routes/items.rs", "Cargo.lock", "unknown"):
            with self.subTest(path):
                self.assertNotIn("php", suites(path))
                self.assertNotIn("php", check.decide({path}, everything=True))

    def test_folders_of_the_e2e_tests(self):
        """Every test and fixture is in shared/ or rust/, and shared/ does not depend on rust/."""
        for path in (check.ROOT / "e2e").glob("[tf]*/**/*.ts"):
            name = path.relative_to(check.ROOT / "e2e").as_posix()
            if not name.startswith(("tests/", "fixtures/")):
                continue
            with self.subTest(name):
                self.assertRegex(name, r"^(tests/(shared|rust)/(api|ui)/[^/]+\.spec\.ts|fixtures/(shared|rust)/[^/]+\.ts)$")
                if "/shared/" in name:
                    text = path.read_text()
                    self.assertNotRegex(text, r"""['"]\.[^'"]*/rust/""", "shared code imports Rust-only code")
                    self.assertNotIn("process.env.TARGET", text, "Rust-only tests belong into tests/rust/")


class Running(unittest.TestCase):
    def run_lanes(self, cargo, docker):
        (check.ROOT / "target").mkdir(exist_ok=True)
        with tempfile.TemporaryDirectory(dir=check.ROOT / "target") as folder:
            with mock.patch.object(check, "LOGS", Path(folder)), mock.patch("builtins.print"), \
                    mock.patch.object(check, "LANES", [{"unit": cargo}, {"e2e": docker}]):
                return check.run({"unit", "e2e"}, "dev", [])

    def test_docker_checks_can_wait_for_cargo(self):
        wait = 'folder=$(dirname "$E2E_WAIT_WHILE_EXISTS"); while [ -e "$E2E_WAIT_WHILE_EXISTS" ]; do sleep 0.05; done; '
        self.assertEqual(self.run_lanes('sleep 0.3; touch "$(dirname "$E2E_WAIT_WHILE_EXISTS")/done"',
                                        wait + 'test -e "$folder/done"'), [])
        self.assertEqual(self.run_lanes("false", wait), ["unit"], "a failure of Cargo also ends the waiting")


class Recording(unittest.TestCase):
    """The task tracker ignores test results outside of steps, so every suite must be one."""

    def commands(self, tracker, build="dev"):
        with mock.patch.object(check.shutil, "which", return_value=tracker):
            return {suite: check.shell_command(suite, command, build, ["a.spec.ts"])
                    for lane in check.LANES for suite, command in lane.items()}

    def test_every_suite_is_one_step(self):
        recipes = (check.ROOT / "justfile").read_text()
        for suite, command in self.commands("/bin/task-tracker").items():
            with self.subTest(suite):
                if suite in ("e2e", "e2e-files", "php"):
                    self.assertNotIn("task-tracker", command, "the recipe has the step")
                    name = re.fullmatch(r"just (\S+)( a\.spec\.ts)?", command)[1]
                    recipe = re.search(rf"^{name} .*:\n((?: .*\n)+)", recipes, re.M)[1]
                    self.assertEqual(recipe.count("{{step}}"), 1)
                else:
                    self.assertEqual(command.count(f"task-tracker step --name {suite} -- "), 1)

    def test_commands_stay_the_same_without_the_tracker(self):
        commands = self.commands(None)
        self.assertEqual(commands["fmt"], "cargo fmt --all -- --check")
        self.assertEqual(commands["e2e-files"], "just test-rust-dev a.spec.ts")
        self.assertNotIn("task-tracker", " ".join(commands.values()))

    def test_only_the_full_run_uses_the_release_image(self):
        recipes = {"dev": "just test-rust-dev", "release": "just test-rust-parallel"}
        for build, e2e in recipes.items():
            with self.subTest(build):
                commands = self.commands(None, build)
                self.assertEqual(commands["e2e"], e2e)
                self.assertEqual(commands["mysql"], f"just test-mysql-migration {build}")
                self.assertTrue(commands["drop-in"].endswith(f" just test-drop-in {build}"))
        for mode, build in (("all", "release"), ("affected", "dev")):
            with self.subTest(mode), mock.patch.object(check, "run", return_value=[]) as run, \
                    mock.patch.object(check, "changed_paths", return_value={"Cargo.lock"}), \
                    mock.patch.object(check, "git", return_value="base"), mock.patch("builtins.print"), \
                    mock.patch("sys.argv", ["check.py", mode]):
                check.main()
                self.assertEqual(run.call_args.args[1], build)


class ChangedPaths(unittest.TestCase):
    def setUp(self):
        # Git sets GIT_DIR in hooks and `rebase --exec`. The commands below would then change this repository.
        clean = {name: value for name, value in os.environ.items() if not name.startswith("GIT_")}
        patch = mock.patch.dict(os.environ, clean, clear=True)
        patch.start()
        self.addCleanup(patch.stop)

    def test_all_kinds_of_changes_count(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)

            def git(*args):
                subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@example.com", *args],
                               cwd=root, check=True, capture_output=True)

            git("init", "-q")
            (root / ".gitignore").write_text("ignored\n")
            for name in ("same", "committed", "edited", "deleted", "old"):
                (root / name).write_text(f"content of {name}\n" * 5)
            git("add", ".")
            git("commit", "-qm", "base")
            git("tag", "base")
            (root / "committed").write_text("changed\n")
            git("commit", "-qam", "change")
            (root / "edited").write_text("changed\n")
            (root / "deleted").unlink()
            git("mv", "old", "renamed")
            (root / "new file").write_text("")
            (root / "ignored").write_text("")
            self.assertEqual(check.changed_paths("base", cwd=root),
                             {"committed", "edited", "deleted", "old", "renamed", "new file"})
            self.assertEqual(check.changed_paths("base", "HEAD", cwd=root), {"committed"})


class Pages(unittest.TestCase):
    def test_the_e2e_tests_visit_every_page(self):
        root = Path(__file__).parent.parent
        router = (root / "crates/web/src/router.rs").read_text()
        visited = (root / "e2e/tests/rust/ui/all-pages.spec.ts").read_text()
        pages = re.findall(r'#\[at\("([^"]+)"\)\]', router)
        self.assertGreater(len(pages), 80)
        missing = [page for page in pages if f"['{page}', " not in visited]
        missing.remove("/first-connection")  # has a test of its own
        self.assertEqual(missing, [], "add these pages to all-pages.spec.ts")


if __name__ == "__main__":
    unittest.main()
