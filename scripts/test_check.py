import os
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import check

# What every change runs
ALWAYS = {"tool-tests", "fmt", "clippy", "clippy-web"}
FULL = ALWAYS | {"unit", "typecheck", "e2e", "nix", "mysql", "drop-in"}


def suites(*paths, php=()):
    return set(check.decide(set(paths), php))


class Rules(unittest.TestCase):
    def test_every_rule(self):
        server = {"unit", "e2e", "drop-in"}
        cases = {
            "README.md": set(),
            "docs/implementation_plan.md": set(),
            "Cargo.lock": FULL,
            "Cargo.toml": FULL,
            "crates/server/Cargo.toml": FULL,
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
            "crates/web/styles.css": {"unit-web", "e2e"},
            "e2e/tests/api/features.spec.ts": {"typecheck", "e2e-files"},
            "e2e/fixtures/db.ts": {"typecheck", "e2e"},
            "e2e/adapters/yew-spa.ts": {"typecheck", "e2e"},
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

    def test_no_change_runs_nothing(self):
        self.assertEqual(suites(), set())

    def test_larger_suites_replace_the_smaller_ones(self):
        both = suites("crates/web/src/app.rs", "crates/server/src/lib.rs", "e2e/tests/ui/features.spec.ts")
        self.assertEqual(both, ALWAYS | {"unit", "e2e", "drop-in", "typecheck"})

    def test_full_run_does_not_select(self):
        self.assertEqual(set(check.decide({"README.md"}, everything=True)), FULL)
        self.assertEqual(set(check.decide(set(), everything=True)), FULL)


class PhpTests(unittest.TestCase):
    FILES = {
        "e2e/tests/api/shared.spec.ts": "import { a } from '../../fixtures/api-client';\nimport { b } from '../../fixtures/bulk';",
        "e2e/tests/api/rust-only.spec.ts": "import { a } from '../../fixtures/media';",
        "e2e/fixtures/api-client.ts": "import { test } from '@playwright/test';",
        "e2e/fixtures/bulk.ts": "import {\n  getPool,\n} from './db';",
        "e2e/fixtures/db.ts": "export {};",
        "e2e/fixtures/media.ts": "export {};",
    }

    def setUp(self):
        self.suite = check.php_suite({"e2e/tests/api/shared.spec.ts"}, lambda path: self.FILES.get(path, ""))

    def test_changes_to_the_php_suite_run_it(self):
        for path in ("e2e/tests/api/shared.spec.ts", "e2e/fixtures/api-client.ts", "e2e/fixtures/db.ts",
                     "e2e/adapters/legacy-php.ts"):
            with self.subTest(path):
                self.assertIn("php", suites(path, php=self.suite))
                self.assertIn("php", check.decide({path}, self.suite, everything=True))

    def test_other_changes_do_not(self):
        for path in ("e2e/tests/api/rust-only.spec.ts", "e2e/fixtures/media.ts", "e2e/adapters/yew-spa.ts",
                     "crates/server/src/routes/items.rs", "Cargo.lock", "unknown"):
            with self.subTest(path):
                self.assertNotIn("php", suites(path, php=self.suite))
                self.assertNotIn("php", check.decide({path}, self.suite, everything=True))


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


if __name__ == "__main__":
    unittest.main()
