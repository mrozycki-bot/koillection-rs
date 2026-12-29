# Contributing & Quality Gates

During development, every commit must pass formatting, linting, and all tests that `just check-affected` selects. Before a task is merged, its branch is squashed into a single commit and rebased onto `staging`, and that commit must pass every gate below (`just check-all`).

## Checking & Merging a Task

- **During development:** `just check-affected` compares your work, including uncommitted and new files, with the merge base with `staging`. It prints why it runs or skips each suite and then runs the selected ones. `just check-affected --dry-run` only prints the decision. The rules are in `scripts/check.py`; a path without a rule runs the full suite. The suites that test the Docker image use the development image, so a problem of the production image shows up only in the full run.
- **Before merging:**
  1. Squash the branch into one commit and rebase it onto `staging`. The commit message explains the whole task: what changed and why.
  2. Run `just check-all` on exactly that commit, without uncommitted changes.
  3. Fast-forward `staging` to it. If `staging` has moved in the meantime, rebase and run `just check-all` again.
- The full run must not use the selection. A test that fails there but was not selected is a bug in the selection rules and gets a new rule. There are two exceptions: the rule for the tests against Legacy PHP, see section 4, and `nix` after a change to a `Cargo.toml` or `Cargo.lock`. Compiling all dependencies again in Nix takes minutes, so `just check-affected` leaves it to the full run. If you expect problems there, for example with a crate that needs a system library, run `just nix-check` yourself.
- **Recording:** agents run every test and check through the user's task tracker, which records how long it took and what failed. `just check-affected --dry-run` needs no recording.
  - During development: `task-tracker run --task KOI-12 --reason development -- just check-affected`
  - Before merging: `task-tracker run --task KOI-12 --reason pre-merge -- just check-all`
  - For checks of a whole plan, use `--plan KOI-P1` instead of `--task`.
  - A failure counts as known only if the same test also failed in the latest earlier run on a clean `staging`. When a failure looks old, repeat that run in the main checkout, on `staging` without any changes or new files: `task-tracker run --reason baseline -- just check-all`

  Without `task-tracker`, call the recipes directly; they work the same.
- One commit per task keeps `git bisect` reliable: every commit on `staging` has passed the full run. Split large tasks where that makes sense. For example, merge a pure move of code before the change itself.
- Never run the tests from `git rebase --exec`, `git bisect run` or Git hooks. Git sets variables there that can make tests write into this repository.

## 1. Formatting
- `cargo fmt --all -- --check` must pass with **zero diffs**.

## 2. Linting (Zero Warnings)
- `cargo clippy --workspace --all-targets -- -D warnings` must pass with **zero warnings**.
- `cargo clippy --target wasm32-unknown-unknown -p koillection-web -- -D warnings` must pass with **zero warnings**.
- `#[expect(...)]` attributes are allowed **only** in rare cases where a lint cannot reasonably be satisfied; **every `#[expect(...)]` must include an inline comment immediately above it explaining why it is necessary**.
- Never use `#[allow(...)]` to silence clippy warnings.

## 3. Unit & Integration Tests
- `cargo nextest run --workspace` must pass 100% before merging; during development, the selected crates. The checks need [cargo-nextest](https://nexte.st) 0.9.143 or later.
- Nextest does not run doctests. Write unit tests instead.
- All new domain logic (search normalization, visibility cascade, cached-values calculation, advanced search SQL builder, scraper extraction/SSRF guard, import validation/ZIP security) must have thorough unit tests.

## 4. E2E Regression Gate
- All E2E tests specified for the current stage **and all E2E tests from every previous stage** must pass against the Rust version, in the full run on the squashed and rebased commit. If `staging` moves again, the full run is repeated.
- The tests against Legacy PHP (`just test-php`) are not part of verification. They must pass only when a change modifies the PHP test suite: `e2e/tests/shared/`, `e2e/fixtures/shared/` and `e2e/adapters/legacy-php.ts`. `just check-affected` and `just check-all` find this out and then run them.
- **Never** add `#[ignore]`, `.skip()`, `.fixme()`, loosen assertions, or delete/modify existing E2E test expectations to make a stage pass. If a test fails, fix the implementation. If a genuine bug in a Stage 1 test is discovered, verify the fix against the Legacy PHP instance first and confirm both implementations pass.
- Tests of koillection-rs only are in `e2e/tests/rust/`, and helpers that only they use in `e2e/fixtures/rust/`. The `shared/` folders never import from them. Work on Rust-only code must not need a change in `shared/`: change it only to add or correct a comparison with Legacy PHP.
- Not running unselected tests during development is not skipping.

## 5. Database & Drop-In Parity
- Never alter existing `koi_*` table names, column names, UUID `CHAR(36)` PK types (UUID v7 for new rows), `koi_log.object_class` PHP FQCN values (`App\Entity\*`), relative upload paths (`uploads/...`, no leading slash), or JSON column schemas in ways that break compatibility with an existing Koillection v1.9.1 PostgreSQL database.
- Diverging from Legacy PHP is fine for security reasons, as long as the fix does not harm safe use cases. Safe requests must keep working without any change by the caller. List each such difference in the README, under "Deliberate differences from Legacy PHP".
