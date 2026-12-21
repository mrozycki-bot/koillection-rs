# koillection-rs

A Rust + Yew (WASM) drop-in replacement for [Koillection](https://github.com/benjaminjonard/koillection) v1.9.1 with 100% PostgreSQL schema parity, Legacy `/api/*` compatibility, and a decoupled Yew SPA frontend.

## Repository Structure

- `e2e/` — Dual-target Playwright + API E2E test suite (`TARGET=legacy-php` or `TARGET=rust-yew`).
- `crates/shared/` — *(Stage 2+)* Shared DTOs, enums, IRI helpers, and `SearchNormalizer`.
- `crates/server/` — *(Stage 2+)* Axum HTTP server, SQLx PostgreSQL layer, JWT/auth, image/thumbnail processing, Tokio background workers, and CLI commands.
- `crates/web/` — *(Stage 2+)* Yew WASM SPA built with Trunk.

## Running the E2E Suite Against Legacy PHP

```bash
cd e2e
# Start PostgreSQL, mock HTTP server, and Legacy PHP Koillection
docker compose -f docker-compose.e2e.yml --profile legacy-php up -d --build --wait

# Run all E2E tests in the Playwright container
docker compose -f docker-compose.e2e.yml --profile runner run --rm \
  -e TARGET=legacy-php \
  -e BASE_URL=http://koillection-legacy \
  playwright sh -c "npm ci && npx playwright test"

# Run a specific tag (e.g., @api-collections)
docker compose -f docker-compose.e2e.yml --profile runner run --rm \
  -e TARGET=legacy-php \
  -e BASE_URL=http://koillection-legacy \
  playwright npx playwright test --grep @api-collections
```
