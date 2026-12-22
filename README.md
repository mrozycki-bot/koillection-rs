# koillection-rs

A Rust + Yew (WASM) drop-in replacement for [Koillection](https://github.com/benjaminjonard/koillection) v1.9.1 with 100% PostgreSQL schema parity, Legacy `/api/*` compatibility, and a decoupled Yew SPA frontend.

## Repository Structure

- `crates/shared/` — Shared DTOs, enums, IRI helpers, and `SearchNormalizer`.
- `crates/server/` — Axum HTTP server, SQLx PostgreSQL/MySQL layer, JWT/auth, image/thumbnail processing, Tokio background workers, and CLI maintenance subcommands.
- `crates/web/` — Yew WASM SPA built with Trunk.
- `migrations/` — Idempotent PostgreSQL schema baseline (`koi_*` tables + default configuration).
- `docker/` — Production container entrypoint script with optional `PUID`/`PGID` support.
- `e2e/` — Dual-target Playwright + API E2E test suite (`TARGET=legacy-php` or `TARGET=rust-yew`) and drop-in/migration verification scripts.

## Production Drop-In Deployment (Docker)

`koillection-rs` is designed to be a direct drop-in replacement for an existing Koillection v1.9.1 PostgreSQL deployment: point the container at your existing PostgreSQL database, `/uploads` volume, and JWT keypair.

### Environment Variables

| Variable | Default | Notes |
| --- | --- | --- |
| `APP_SECRET` | `dev-app-secret` | Application secret (drop-in compatible with Symfony). |
| `JWT_PASSPHRASE` | *(empty)* | Passphrase used to decrypt/encrypt the RSA JWT private key. |
| `JWT_SECRET_KEY` | `%kernel.project_dir%/config/jwt/private.pem` | Supports legacy `%kernel.project_dir%` placeholder. |
| `JWT_PUBLIC_KEY` | `%kernel.project_dir%/config/jwt/public.pem` | Supports legacy `%kernel.project_dir%` placeholder. |
| `DB_HOST` / `DB_PORT` / `DB_NAME` / `DB_USER` / `DB_PASSWORD` | `localhost` / `5432` / `koillection` / `postgres` / `password` | Standard Koillection PostgreSQL connection vars (or `DATABASE_URL`). |
| `DB_DRIVER` / `DB_VERSION` | *(ignored)* | Gracefully tolerated for drop-in `docker-compose.yml` compatibility. |
| `FRANKENPHP_SERVER_NAME` | `:80` | Parsed for `:PORT` (defaults to `:80`). **HTTP-only in Rust**: TLS/HTTPS termination is handled by an external reverse proxy (Caddy, Nginx, Traefik, etc.). |
| `CORS_ALLOW_ORIGIN` | *(allow any)* | Regex pattern for allowed CORS origins (matches Legacy PHP). |
| `UPLOAD_MAX_FILESIZE` | `100M` | Max HTTP upload body size (e.g. `20M`, `100M`, `1G`). |
| `PUID` / `PGID` | *(unset)* | Optional UID/GID user-switching in Docker when starting as `root`. |

> **Optional Chromium layer:** Pass `--build-arg INSTALL_CHROMIUM=true` to `docker build` if you want Chromium bundled in the runtime image.

## CLI Maintenance Subcommands

All maintenance commands are built directly into the `koillection-rs` binary (also installed at `/app/koillection-server` inside Docker):

```bash
# Default: run idempotent migrations, ensure JWT keypair, refresh cached values,
# and start the HTTP server + background import worker + hourly cleanup scheduler
koillection-rs serve

# Recompute cached_values JSON for all users' collections, albums, and wishlists
koillection-rs refresh-cached-values

# Regenerate _small (300px) and _large (600px) thumbnails in the configured thumbnails-format
koillection-rs regenerate-thumbnails

# Rebuild missing create koi_log entries (App\Entity\* object_class) and update object_deleted flags
koillection-rs regenerate-logs

# Remove orphaned files in uploads/ not referenced in the database (protects koi_datum.video & app-logo branding)
koillection-rs clean-up [--dry-run]

# Migrate an existing MySQL/MariaDB Koillection database into PostgreSQL
koillection-rs migrate-from-mysql <mysql-url> <postgres-url>
```

### Migrating from MySQL / MariaDB to PostgreSQL

Inside a single PostgreSQL transaction, `migrate-from-mysql` ensures the PostgreSQL schema exists, drops all foreign keys (safely handling the `koi_user` ↔ `koi_display_configuration` cycle and self-referential `parent_id` FKs), truncates target `koi_*` tables, batch-copies every table with MySQL→PostgreSQL type conversions (`TINYINT(1)` → `BOOLEAN`, `LONGTEXT`/`JSON` → `JSON`, `DATETIME` → `TIMESTAMP`, etc.), resets sequences, recreates all foreign keys, and validates exact row-count parity (rolling back on any mismatch).

```bash
docker run --rm --network <your-network> koillection-rs \
  migrate-from-mysql \
  "mysql://user:password@mysql-host:3306/koillection" \
  "postgresql://postgres:password@postgres-host:5432/koillection"
```

## Development & Verification Recipes (`just`)

```bash
# Run full E2E test suite against Rust rewrite
just test-rust

# Run full E2E test suite against Legacy PHP
just test-php

# Typecheck Playwright E2E TypeScript
just e2e-typecheck

# Verify Legacy PHP -> koillection-rs drop-in parity (DB + /uploads + JWT keys)
just test-drop-in

# Verify MySQL 8 -> PostgreSQL migration + koillection-rs boot & API parity
just test-mysql-migration
```
