set shell := ["bash", "-euo", "pipefail", "-c"]

compose := "docker compose -f e2e/docker-compose.e2e.yml"

# Show available recipes
default:
    @just --list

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
    {{compose}} --profile runner run --rm playwright npm run typecheck

# Run E2E tests against Legacy PHP (pass optional Playwright args, e.g. `just test-php --grep @api-auth`)
test-php *args:
    {{compose}} --profile legacy-php up -d --wait
    {{compose}} --profile runner run --rm \
        -e TARGET=legacy-php \
        -e BASE_URL=http://koillection-legacy \
        playwright sh -c 'if [ ! -d node_modules/@playwright ]; then npm install --no-audit --no-fund; fi && npx playwright test "$@"' -- {{args}}

# Run E2E tests against Rust rewrite (pass optional Playwright args, e.g. `just test-rust --grep @api-auth`)
test-rust *args:
    {{compose}} --profile rust-yew up -d --wait
    {{compose}} --profile runner run --rm \
        -e TARGET=rust-yew \
        -e BASE_URL=http://koillection-rust \
        playwright sh -c 'if [ ! -d node_modules/@playwright ]; then npm install --no-audit --no-fund; fi && npx playwright test "$@"' -- {{args}}

# Run only API E2E tests against target (legacy-php or rust-yew)
test-api target="legacy-php" *args:
    @if [ "{{target}}" = "rust-yew" ]; then just test-rust tests/api {{args}}; else just test-php tests/api {{args}}; fi

# Run only UI E2E tests against target (legacy-php or rust-yew)
test-ui target="legacy-php" *args:
    @if [ "{{target}}" = "rust-yew" ]; then just test-rust tests/ui {{args}}; else just test-php tests/ui {{args}}; fi

# --- Stage 12 Drop-In & Migration Verification ---

# Verify Legacy PHP -> koillection-rs drop-in parity (PostgreSQL DB + /uploads + JWT keys)
test-drop-in:
    bash e2e/scripts/test-drop-in.sh

# Verify MySQL 8 -> PostgreSQL migration + koillection-rs boot & API parity
test-mysql-migration:
    bash e2e/scripts/test-mysql-migration.sh
