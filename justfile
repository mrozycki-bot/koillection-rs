set shell := ["bash", "-euo", "pipefail", "-c"]

compose := "docker compose -f e2e/docker-compose.e2e.yml"

git_dir := `git rev-parse --path-format=absolute --git-common-dir`

# The source of Legacy PHP: next to the main checkout, also when this is a linked worktree
export LEGACY_PHP_DIR := env("LEGACY_PHP_DIR", parent_directory(parent_directory(git_dir)) / "koillection")

# Always use a git+file: flake reference here. `path:` copies the whole folder,
# including the multi-GB target/, into the Nix store on every source change.
# The folder keeps its path in the container and the Git folder is mounted too, because the .git
# file of a linked worktree points there.
nix_docker := "docker run --rm -v '" + justfile_directory() + ":" + justfile_directory() + ":ro' -v '" + git_dir + ":" + git_dir + ":ro' -v nix_koillection_cache:/nix nixos/nix:latest nix --extra-experimental-features 'nix-command flakes'"
nix_flake := "git+file://" + justfile_directory()

# Marks a part of a check for the task tracker. Without task-tracker it only runs the command after `--`
step := if `command -v task-tracker || true` != "" { "task-tracker step --name" } else { "sh -c 'while [ \"$1\" != -- ]; do shift; done; shift; exec \"$@\"' step" }

# Show available recipes
default:
    @just --list

# --- Checks (see CONTRIBUTING.md) ---

# During development: run the suites that your changes since the merge base with `staging` can affect (--dry-run only lists them)
check-affected *args:
    @python3 scripts/check.py affected {{args}}

# Before merging: run every suite, without selection
check-all *args:
    @python3 scripts/check.py all {{args}}

# --- Local Docker: Legacy PHP ---

# Build and start Legacy PHP Koillection + PostgreSQL (http://localhost:8081)
php-up:
    {{compose}} --profile legacy-php up -d --build --wait

# Stop Legacy PHP Docker stack
php-down:
    {{compose}} --profile legacy-php down

# Tail Legacy PHP container logs
php-logs:
    {{compose}} --profile legacy-php logs -f koillection-legacy

# --- Local Docker: Rust Rewrite ---

# Build and start Rust + Yew koillection-rs + PostgreSQL (http://localhost:8082)
rust-up:
    {{compose}} --profile rust-yew up -d --build --wait

# Stop Rust Docker stack
rust-down:
    {{compose}} --profile rust-yew down

# Tail Rust container logs
rust-logs:
    {{compose}} --profile rust-yew logs -f koillection-rust

# Stop all Docker stacks and remove containers
down:
    {{compose}} --profile legacy-php --profile rust-yew --profile runner down

# --- E2E Tests ---

# Install npm dependencies inside the Playwright runner volume
e2e-install:
    {{compose}} --profile runner run --rm playwright npm install --no-audit --no-fund

# Typecheck the E2E TypeScript code
e2e-typecheck:
    {{compose}} --profile runner run --rm --no-deps playwright sh -c 'scripts/install.sh && npm run typecheck'

# Run E2E tests against Legacy PHP (pass optional Playwright args, e.g. `just test-php --grep @api-auth`)
test-php *args:
    {{compose}} --profile legacy-php up -d --wait
    {{step}} php --report e2e/report.json -- {{compose}} --profile runner run --rm \
        -e TARGET=legacy-php \
        -e BASE_URL=http://koillection-legacy \
        playwright sh -c 'if [ ! -d node_modules/@playwright ]; then npm install --no-audit --no-fund; fi && npx playwright test "$@"' -- {{args}}

# Run E2E tests against Rust rewrite (pass optional Playwright args, e.g. `just test-rust --grep @api-auth`)
test-rust *args:
    {{compose}} --profile rust-yew up -d --wait
    {{step}} e2e --report e2e/report.json -- {{compose}} --profile runner run --rm \
        -e TARGET=rust-yew \
        -e BASE_URL=http://koillection-rust \
        playwright sh -c 'if [ ! -d node_modules/@playwright ]; then npm install --no-audit --no-fund; fi && npx playwright test "$@"' -- {{args}}

# Run E2E tests against Rust rewrite on several stacks at once (4, or $E2E_STACKS), with the production image
test-rust-parallel *args:
    {{step}} e2e --report e2e/report.json -- bash e2e/scripts/test-parallel.sh release {{args}}

# The same with a development image that builds much faster after an edit. Before merging, use `test-rust-parallel`
test-rust-dev *args:
    {{step}} e2e --report e2e/report.json -- bash e2e/scripts/test-parallel.sh dev {{args}}

# Run only API E2E tests against target (legacy-php or rust-yew)
test-api target="legacy-php" *args:
    @if [ "{{target}}" = "rust-yew" ]; then just test-rust --project api {{args}}; else just test-php --project api {{args}}; fi

# Run only UI E2E tests against target (legacy-php or rust-yew)
test-ui target="legacy-php" *args:
    @if [ "{{target}}" = "rust-yew" ]; then just test-rust --project ui {{args}}; else just test-php --project ui {{args}}; fi

# --- Stage 12 Drop-In & Migration Verification ---

# Verify Legacy PHP -> koillection-rs drop-in parity (PostgreSQL DB + /uploads + JWT keys)
test-drop-in build="release":
    bash e2e/scripts/test-drop-in.sh {{build}}

# Verify MySQL 8 -> PostgreSQL migration + koillection-rs boot & API parity
test-mysql-migration build="release":
    bash e2e/scripts/test-mysql-migration.sh {{build}}

# --- Nix (in Docker, no local Nix needed) ---

# Run all flake checks (new files must be `git add`ed first)
nix-check *args:
    {{nix_docker}} flake check --print-build-logs "{{nix_flake}}" {{args}}

# Build a flake package, e.g. `just nix-build koillection-server`
nix-build package="default" *args:
    {{nix_docker}} build --no-link --print-out-paths --print-build-logs "{{nix_flake}}#{{package}}" {{args}}

# Empty the Nix cache volume (the next build starts from scratch)
nix-gc:
    {{nix_docker}} store gc
