# koillection-rs

A Rust + Yew (WASM) drop-in replacement for [Koillection](https://github.com/benjaminjonard/koillection) v1.9.1 with 100% PostgreSQL schema parity, Legacy `/api/*` compatibility, and a decoupled Yew SPA frontend.

## Repository Structure

- `crates/shared/` — Shared DTOs, enums, IRI helpers, and `SearchNormalizer`.
- `crates/server/` — Axum HTTP server, SQLx PostgreSQL/MySQL layer, JWT/auth, image/thumbnail processing, Tokio background workers, and CLI maintenance subcommands.
- `crates/web/` — Yew WASM SPA built with Trunk.
- `migrations/` — Idempotent PostgreSQL schema baseline (`koi_*` tables + default configuration).
- `docker/` — Production container entrypoint script with optional `PUID`/`PGID` support.
- `nix/` — NixOS service module (`nix/module.nix`) exposed via `flake.nix`.
- `e2e/` — Dual-target Playwright + API E2E test suite (`TARGET=legacy-php` or `TARGET=rust-yew`) and drop-in/migration verification scripts.

## Production Drop-In Deployment (Docker)

`koillection-rs` is designed to be a direct drop-in replacement for an existing Koillection v1.9.1 PostgreSQL deployment: point the container at your existing PostgreSQL database, `/uploads` volume, and JWT keypair.

### Environment Variables

| Variable | Default | Notes |
| --- | --- | --- |
| `APP_SECRET` | *(required)* | Encrypts the stored GitHub access tokens and SSH keys. The server refuses to start when it is missing, empty or `dev-app-secret`. Keep the value of an existing Koillection installation, or generate one with `openssl rand -hex 32`. See [Application secret](#application-secret). |
| `APP_SECRET_PREVIOUS` | *(unset)* | The old `APP_SECRET`, needed only when you change it. |
| `JWT_PASSPHRASE` | *(empty)* | Passphrase used to decrypt/encrypt the RSA JWT private key. |
| `JWT_SECRET_KEY` | `%kernel.project_dir%/config/jwt/private.pem` | Supports legacy `%kernel.project_dir%` placeholder. |
| `JWT_PUBLIC_KEY` | `%kernel.project_dir%/config/jwt/public.pem` | Supports legacy `%kernel.project_dir%` placeholder. |
| `DB_HOST` / `DB_PORT` / `DB_NAME` / `DB_USER` / `DB_PASSWORD` | `localhost` / `5432` / `koillection` / `postgres` / `password` | Standard Koillection PostgreSQL connection vars (or `DATABASE_URL`). |
| `DB_DRIVER` / `DB_VERSION` | *(ignored)* | Gracefully tolerated for drop-in `docker-compose.yml` compatibility. |
| `LISTEN_ADDR` | `0.0.0.0` | IP address to bind the HTTP listener on (e.g. `127.0.0.1` behind a reverse proxy). |
| `FRANKENPHP_SERVER_NAME` | `:80` | Parsed for `:PORT` (defaults to `:80`). **HTTP-only in Rust**: TLS/HTTPS termination is handled by an external reverse proxy (Caddy, Nginx, Traefik, etc.). |
| `CORS_ALLOW_ORIGIN` | `^https?://(localhost\|127\.0\.0\.1)(:[0-9]+)?$` | Regular expression for the other origins whose web pages may use the API with a token. The default is the one of Legacy PHP. The server refuses to start when the expression is invalid. See [Access from other origins](#access-from-other-origins). |
| `COOKIE_SECURE` | `auto` | Whether the login cookie is sent only over HTTPS: `auto`, `always` or `never`. The server refuses to start with any other value. See [HTTPS and the login cookie](#https-and-the-login-cookie). |
| `UPLOAD_MAX_FILESIZE` | `100M` | Max HTTP upload body size (e.g. `20M`, `100M`, `1G`). |
| `ALLOWED_LOCAL_SERVERS` | *(empty)* | Servers on the local network that scraping and image downloads of CSV imports may connect to, as comma-separated `host:port` entries (e.g. `nas.lan:8080,192.168.1.5:80`). By default only public addresses are allowed. An entry matches only that exact host and port. Cloud metadata and link-local addresses are always blocked. |
| `PUID` / `PGID` | *(unset)* | Optional UID/GID user-switching in Docker when starting as `root`. |

Unlike the PHP version, scraping from a URL does not run the JavaScript of the page, so content that a page loads with JavaScript is not found. As a workaround, open the page in your browser, save it as a complete web page and choose "From File" in the scrape panel. Images and links that have a relative address in the saved file are left empty, which includes the images that the browser saved next to the file. Images with a full `http` or `https` address are downloaded by the server.

`ALLOWED_LOCAL_SERVERS` does not apply to the GitHub Pages export. Which git servers it may use is a setting on the admin configuration page. By default all public servers are allowed, over `https` on port 443 or `ssh` on port 22 or 443, and no local ones. Exports to a local git server stop until an admin allows it there. Access tokens that were used over `http://` were sent unencrypted and should be replaced. Exports over `https` need git 2.37 or later on the server.

Outgoing requests for scraping do not use a proxy: `HTTP_PROXY` and similar variables are ignored, because the address checks cannot hold when a proxy makes the connection.

### Application secret

`APP_SECRET` is used only to encrypt the credentials of the GitHub Pages export. Logins do not depend on it (they use the JWT keypair), so changing it signs nobody out. Maintenance commands do not need it.

**Updating from a version that started without `APP_SECRET`:** set it before you update. At startup, credentials that were encrypted with the old public default are encrypted again with your secret. The old default is publicly known, so if you used the GitHub export without an `APP_SECRET`, also replace the access token or deploy key.

**Changing the secret:** set `APP_SECRET` to the new value and `APP_SECRET_PREVIOUS` to the old one, then restart. If any credentials used the old value, the server logs that it re-encrypted them. You can then remove `APP_SECRET_PREVIOUS`. When you run several servers on one database, stop those with the old secret first: they cannot read the re-encrypted credentials.

A credential that neither secret can decrypt is kept unchanged and logged as a warning. The server still starts, but the GitHub export of that user fails until you set the right `APP_SECRET_PREVIOUS` or the user enters the credential again.

### HTTPS and the login cookie

The server itself speaks only plain HTTP, so it has to find out whether the browser uses HTTPS. With `COOKIE_SECURE=auto` it looks at the `Origin` header, which browsers send with every login, and otherwise at the first value of the `X-Forwarded-Proto` header of your reverse proxy. This is the only forwarded header that the server uses. Anyone can send these headers, but they change only the response to the same request.

Over HTTPS, the login cookie is marked `Secure`, and responses contain `Strict-Transport-Security: max-age=31536000`. Browsers then use only HTTPS for this host name, on every port, for one year. If other services on the same host name need plain HTTP, set `COOKIE_SECURE=never` or remove the header in the proxy.

- `auto` fits plain HTTP on a home network as well as a reverse proxy, also when you use both.
- `always` treats every request as HTTPS. Logging in over plain HTTP then fails, because browsers drop the cookie.
- `never` treats every request as plain HTTP.

### Access from other origins

Changes that a web page of another origin sends with the login cookie are refused with status 403. Another port on the same host is another origin, too. This cannot be switched off: `CORS_ALLOW_ORIGIN` only decides which origins may use the API with a token (`Authorization: Bearer …`, from `POST /api/authentication_token`). Scripts and phone apps outside a browser need no setting.

**Updating from an earlier version of koillection-rs:** without `CORS_ALLOW_ORIGIN`, every origin was allowed. Now only `localhost` and `127.0.0.1` are, as in Legacy PHP. Set it if a web app on another origin uses the API, for example to `^https://app\.example\.com$`. The expression is not anchored and ignores case. Lookahead, lookbehind and backreferences are not supported, and a single `*` is not a valid expression.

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

## NixOS Deployment (Flake + Module)

Add `koillection-rs` to your NixOS flake inputs and import `inputs.koillection-rs.nixosModules.default`:

```nix
{
  inputs.koillection-rs.url = "github:your-org/koillection-rs";

  outputs = { nixpkgs, koillection-rs, ... }: {
    nixosConfigurations.my-server = nixpkgs.lib.nixosSystem {
      system = "x86_64-linux"; # or "aarch64-linux"
      modules = [
        koillection-rs.nixosModules.default
        {
          services.koillection-rs = {
            enable = true;
            listenAddress = "127.0.0.1";
            port = 8091;

            # APP_SECRET is required: the build fails when neither environmentFile nor
            # appSecretFile is set. Nix cannot see whether environmentFile contains it, so
            # in that case the server checks it when it starts.

            # Option A: single environment file (sops-nix / agenix)
            environmentFile = "/run/secrets/koillection-rs.env";

            # Option B: individual secret files (loaded via systemd LoadCredential)
            # appSecretFile = "/run/secrets/koillection-app-secret";
            # jwtPassphraseFile = "/run/secrets/koillection-jwt-passphrase";
            # database.passwordFile = "/run/secrets/koillection-db-password";

            # Local auto-provisioned PostgreSQL (or set database.host/port/name/user/passwordFile)
            database.createLocally = true;

            # Optional built-in nginx reverse proxy (80/443 with ACME + client_max_body_size)
            nginx = {
              enable = true;
              hostName = "collections.example.com";
              enableACME = true;
              forceSSL = true;
            };
          };
        }
      ];
    };
  };
}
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

# Run the Nix flake checks / build a package in Docker
just nix-check
just nix-build koillection-server

# Empty the Nix cache volume, nix_koillection_cache (the next build starts from scratch)
just nix-gc
```

The Docker recipes and the Nix development shell set their own `APP_SECRET`. When you start the server in another way, set one yourself, for example `APP_SECRET=local-development cargo run -p koillection-server`.

When running Nix by hand, use `.` or `git+file:` as the flake reference, not `path:`. `path:` copies the whole folder, including `target/`, into the Nix store. Git references only see tracked files, so `git add` new files first.
