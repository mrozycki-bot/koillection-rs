# koillection-rs

A Rust + Yew (WASM) drop-in replacement for [Koillection](https://github.com/benjaminjonard/koillection) v1.9.1 with 100% PostgreSQL schema parity, Legacy `/api/*` compatibility, and a decoupled Yew SPA frontend.

<img src="docs/images/collection.jpg" alt="A collection as a list, with the selected item in a panel at the right" width="100%">

## What You Can Do With It

- Keep collections of anything, inside each other, with your own fields for each item: texts, dates, prices, ratings, lists, pictures, videos and more. Templates add the same fields to every item.
- Show entries as a grid of pictures or as a list with the columns you choose. In a wide window, the list shows the selected item next to it, and the arrow keys go through the rows.
- Tag items, lend them, wish for new ones, collect photos in albums, and tick off your shelves in an inventory.
- Fill in items from web pages, import them from CSV files, and export everything again.
- Share what you choose: every entry can be public, only for signed-in users, or private. Public entries can also become a website of their own in a git repository, such as on GitHub Pages.

The app works in the browser of a computer, a tablet and a phone, in a light and a dark theme that follow the device or your setting. Each user can switch off the features they do not need, and an administrator can set the name, the logo and additional CSS.

| An item | On a phone |
| --- | --- |
| <img src="docs/images/item-dark.jpg" alt="The page of an item in the dark theme: picture, actions, tags and fields" width="560"> | <img src="docs/images/phone.jpg" alt="Three pages on a phone: collections, an inventory, and a form with the button to save at the bottom" width="560"> |

The pictures show invented data.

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

The first start of a new version checks once whether search can find all names and field values, and corrects databases that come from Koillection before 1.9.1. There, search missed names with accents. The server can be used meanwhile, but until this is done, search may still miss some of them. The log says when it is complete.

Names are sorted like in Legacy PHP: numbers in them count by value, so "Volume 2" comes before "Volume 10". For this, the first start of a new version adds the collation `koi_natural` to the database. It needs no special rights, and Legacy PHP does not notice it. PostgreSQL must be built with ICU, as the official images are. Without ICU the server works too, but sorts names alphabetically.

The headings that you choose for your collections, wishlists and albums, and for the lists of a collection or tag, are shown to visitors of your public pages. Older versions showed fixed headings there.

### Environment Variables

| Variable | Default | Notes |
| --- | --- | --- |
| `APP_SECRET` | *(required)* | Encrypts the stored GitHub access tokens and SSH keys. The server refuses to start when it is missing, empty or `dev-app-secret`. Keep the value of an existing Koillection installation, or generate one with `openssl rand -hex 32`. See [Application secret](#application-secret). |
| `APP_SECRET_PREVIOUS` | *(unset)* | The old `APP_SECRET`, needed only when you change it. |
| `JWT_PASSPHRASE` | *(empty)* | Passphrase used to decrypt/encrypt the RSA JWT private key. |
| `JWT_SECRET_KEY` | `%kernel.project_dir%/config/jwt/private.pem` | Supports legacy `%kernel.project_dir%` placeholder. |
| `JWT_PUBLIC_KEY` | `%kernel.project_dir%/config/jwt/public.pem` | Supports legacy `%kernel.project_dir%` placeholder. |
| `DB_HOST` / `DB_PORT` / `DB_NAME` / `DB_USER` / `DB_PASSWORD` | `localhost` / `5432` / `koillection` / `postgres` / `password` | Standard Koillection PostgreSQL connection vars (or `DATABASE_URL`). They are used exactly as written, so a password may contain any characters. Only in `DATABASE_URL` do characters such as `@` or `/` have to be percent-encoded. **If you percent-encoded `DB_PASSWORD` for an earlier version, set the plain password when you update.** |
| `DB_DRIVER` / `DB_VERSION` | *(ignored)* | Gracefully tolerated for drop-in `docker-compose.yml` compatibility. |
| `LISTEN_ADDR` | `0.0.0.0` | IP address to bind the HTTP listener on (e.g. `127.0.0.1` behind a reverse proxy). |
| `FRANKENPHP_SERVER_NAME` | `:80` | Parsed for `:PORT` (defaults to `:80`). **HTTP-only in Rust**: TLS/HTTPS termination is handled by an external reverse proxy (Caddy, Nginx, Traefik, etc.). |
| `CORS_ALLOW_ORIGIN` | `^https?://(localhost\|127\.0\.0\.1)(:[0-9]+)?$` | Regular expression for the other origins whose web pages may use the API with a token. The default is the one of Legacy PHP. The server refuses to start when the expression is invalid. See [Access from other origins](#access-from-other-origins). |
| `COOKIE_SECURE` | `auto` | Whether the login cookie is sent only over HTTPS: `auto`, `always` or `never`. The server refuses to start with any other value. See [HTTPS and the login cookie](#https-and-the-login-cookie). |
| `TRUSTED_PROXIES` | *(unset)* | IP addresses or networks of your reverse proxies, separated by commas (e.g. `127.0.0.1,fd00:5::/64`). Set it when you use a reverse proxy, so that failed logins are limited for each client. The server refuses to start when an entry is invalid. See [Limit for failed logins](#limit-for-failed-logins). |
| `UPLOAD_MAX_FILESIZE` | `100M` | Max HTTP upload body size (e.g. `20M`, `100M`, `1G`). |
| `ALLOWED_LOCAL_SERVERS` | *(empty)* | Servers on the local network that scraping and image downloads of CSV imports may connect to, as comma-separated `host:port` entries (e.g. `nas.lan:8080,192.168.1.5:80`). By default only public addresses are allowed. An entry matches only that exact host and port. Cloud metadata and link-local addresses are always blocked. |
| `OIDC_ISSUER` / `OIDC_CLIENT_ID` / `OIDC_CLIENT_SECRET` / `OIDC_PUBLIC_URL` | *(unset)* | Login through an OpenID Connect provider. Set all four or none; the server refuses to start otherwise. See [Login with OpenID Connect](#login-with-openid-connect). |
| `OIDC_BUTTON_LABEL` | `Use single sign-on` | Text of the button for it on the login page. |
| `PUID` / `PGID` | *(unset)* | Optional UID/GID user-switching in Docker when starting as `root`. |

Unlike the PHP version, scraping from a URL does not run the JavaScript of the page, so content that a page loads with JavaScript is not found. As a workaround, open the page in your browser, save it as a complete web page and open "Fill in from a web page" in the form and choose "From file". Images and links that have a relative address in the saved file are left empty, which includes the images that the browser saved next to the file. Images with a full `http` or `https` address are downloaded by the server.

`ALLOWED_LOCAL_SERVERS` does not apply to the GitHub Pages export. Which git servers it may use is a setting on the admin configuration page. By default all public servers are allowed, over `https` on port 443 or `ssh` on port 22 or 443, and no local ones. Exports to a local git server stop until an admin allows it there. Access tokens that were used over `http://` were sent unencrypted and should be replaced. Exports over `https` need git 2.37 or later on the server.

Exports over SSH check the key of the git server. GitHub's published keys are built in. For every other server, the user who set up the export compares the fingerprint of the key and confirms it once on the export page. **After updating from a version without this check, SSH exports to servers other than GitHub stop until that is done.** They also stop when the server's key changes, until the new key is confirmed. Automatic exports then wait, and the export page says why. The `known_hosts` files of the machine are not used.

An automatic GitHub Pages export starts when nothing has changed for the delay set on the export page, but at the latest 10 minutes after the first change, or twice the delay if that is longer. "Export now" does not wait. Exports that wait or run when the server stops are started again after the next start.

The GitHub Pages export keeps files in the repository that it did not create, but overwrites those at the paths of the exported site. It writes the paths of its files to `.koillection-exported-files.json` in the target folder, and later exports delete only files on that list. A git submodule at the path of a file or folder of the site is replaced too, and its section in `.gitmodules` is removed; other submodules stay. If the target folder itself is or lies in a submodule, the export stops with an error. After you change the target folder or the branch, delete the site in the old place yourself. **Older versions deleted all other files in the target folder.** You can restore them from the git history. The first export after an update removes outdated pages of an older version only if nothing else was committed to the branch since. Otherwise all old files stay, and you can delete them yourself.

An export commits only files that changed, and makes no commit if there are none. The time in the footer of a page is therefore the time at which that page last changed. The first export after an update from a version that put the time of the last export on every page changes all pages once.

The exported site has the look of the app and follows the light or dark mode of the device. It loads nothing from other hosts: its fonts (about 60 KB) and their licences are part of the export. The addresses of its pages are the same as in older versions, but their content is new, so the first export after the update changes all pages once. Without the option for search and filters, the site contains no JavaScript.

The pages of the export list collections, items, and the wishlists and albums on the first page in the order set in their display settings. Entries without a chosen order are sorted by name. Only published fields and entries influence the order: an item is sorted by a private field only if the export contains private content. Older versions always sorted by name, and names with numbers alphabetically, so the next export changes the pages whose order is different now. An update alone does not start an export.

The GitHub Pages export removes metadata such as the GPS position from published images and videos. It does not publish images and videos from which it cannot remove metadata and lists them on the export page: damaged files, images other than JPEG, PNG, WebP and GIF, such as AVIF, and videos other than MP4, MOV and WebM. If an admin chose AVIF as the format of thumbnails, exports with full images use the original in place of the thumbnail, and exports with thumbnails only have no image there. Other attachments, such as PDF, Office and audio files, are published unchanged, except for sound in MP4 files, which is treated like a video. **Exports made by a version without this protection contain the metadata of the original images and videos.** The next export replaces them once, but they stay in the git history of the repository.

Videos are not encoded again. The published file has the same size and quality, but no place, date, device, title, chapters, subtitles or other tracks besides picture and sound. The uploaded file does not change. The compressed picture and sound themselves are not checked: what can be seen and heard stays, and so does data that a few camcorders and programs hide inside of them.

The GitHub Pages export includes the videos of items and collections. Older versions left them out, so **the next export publishes videos that were not public before.** Files over the maximum file size, a setting on the export page, are left out and listed there, and so are files that are missing on the disk. The default is 100 MiB, because GitHub refuses larger files.

The export page shows the size of the exported site after each export, and warns if it is over 1 GB. [GitHub Pages does not publish larger sites](https://docs.github.com/en/pages/getting-started-with-github-pages/github-pages-limits). The warning does not stop the export, because other servers may allow more. Files in the repository that the export did not create are not counted.

Outgoing requests for scraping do not use a proxy: `HTTP_PROXY` and similar variables are ignored, because the address checks cannot hold when a proxy makes the connection.

### Application secret

`APP_SECRET` encrypts the credentials of the GitHub Pages export, and a cookie for the few minutes in which someone signs in at an OpenID Connect provider. Existing logins do not depend on it (they use the JWT keypair), so changing it signs nobody out. Maintenance commands do not need it.

**Updating from a version that started without `APP_SECRET`:** set it before you update. At startup, credentials that were encrypted with the old public default are encrypted again with your secret. The old default is publicly known, so if you used the GitHub export without an `APP_SECRET`, also replace the access token or deploy key.

**Changing the secret:** set `APP_SECRET` to the new value and `APP_SECRET_PREVIOUS` to the old one, then restart. If any credentials used the old value, the server logs that it re-encrypted them. You can then remove `APP_SECRET_PREVIOUS`. When you run several servers on one database, stop those with the old secret first: they cannot read the re-encrypted credentials.

A credential that neither secret can decrypt is kept unchanged and logged as a warning. The server still starts, but the GitHub export of that user fails until you set the right `APP_SECRET_PREVIOUS` or the user enters the credential again.

### HTTPS and the login cookie

The server itself speaks only plain HTTP, so it has to find out whether the browser uses HTTPS. With `COOKIE_SECURE=auto` it looks at the `Origin` header, which browsers send with every login, and otherwise at the first value of the `X-Forwarded-Proto` header of your reverse proxy. Anyone can send these headers, but they change only the response to the same request. The only other forwarded header whose value the server uses is `X-Forwarded-For`, for the [limit for failed logins](#limit-for-failed-logins).

Over HTTPS, the login cookie is marked `Secure`, and responses contain `Strict-Transport-Security: max-age=31536000`. Browsers then use only HTTPS for this host name, on every port, for one year. If other services on the same host name need plain HTTP, set `COOKIE_SECURE=never` or remove the header in the proxy.

- `auto` fits plain HTTP on a home network as well as a reverse proxy, also when you use both.
- `always` treats every request as HTTPS. Logging in over plain HTTP then fails, because browsers drop the cookie.
- `never` treats every request as plain HTTP.

### How long a login lasts

A login in the web app lasts one month, or 24 hours if "Stay signed in" on the login page is not ticked. It is ticked by default, as in Legacy PHP. Without it, the login also stays when the browser is closed, so sign out on shared computers. A new password and disabling the user end all logins. Tokens for API clients last 24 hours.

### Limit for failed logins

After 5 wrong passwords within a minute for the same username or email from the same address, or 25 from the same address in total, the server answers with status 429 until the oldest of these failures is a minute old. The right password is refused then, too. A successful login resets the first limit. The current password that is needed to change a password or email has the same limits. IPv6 addresses count as one when their first 56 bits are equal. The failures are kept in memory, so a restart forgets them.

Behind a reverse proxy, all requests come from the address of the proxy, so set `TRUSTED_PROXIES` to it. The server then takes the address of the client from the `X-Forwarded-For` header, which the proxy must send. For several proxies in a row, list all of them: the client is the last address in the header that is not in the list.

- List only proxies. A client whose own address is in the list can forge its address and try passwords without a limit. For a proxy in Docker, use its own fixed address or a network that only the proxy shares with the server.
- Host names are not supported, because the server compares addresses.
- With `services.koillection-rs.nginx.enable`, the NixOS module adds that nginx on its own. Add other proxies with `services.koillection-rs.trustedProxies`.

Without `TRUSTED_PROXIES`, the server cannot tell the clients behind a proxy apart. When a request with the headers of a proxy comes from a private or loopback address, only the limit of 5 for each username applies, and the server logs a warning. Someone who keeps entering wrong passwords for your username can then also lock you out. A proxy with a public address must be set: otherwise all its clients share the limit of 25.

If you use no proxy, set `TRUSTED_PROXIES=127.0.0.1`. Clients on your local network then cannot avoid the limit of 25 by sending the headers of a proxy.

### Login with OpenID Connect

Users can sign in through one OpenID Connect provider, such as Authentik, Authelia or Keycloak, in addition to their password.

1. Create a confidential client (also called "web application") with the authorization code flow at your provider. Its redirect address is `OIDC_PUBLIC_URL` followed by `/api/auth/oidc/callback`, for example `https://collections.example.com/api/auth/oidc/callback`.
2. Set `OIDC_CLIENT_ID` and `OIDC_CLIENT_SECRET` to the values of this client.
3. Set `OIDC_ISSUER` to the issuer exactly as the provider shows it, including a `/` at the end if there is one. The provider describes itself at this address followed by `/.well-known/openid-configuration`.
4. Set `OIDC_PUBLIC_URL` to the address of the app in the browser, without a path. This login works only at that address, because the provider sends the browser back there. With `COOKIE_SECURE=auto`, its login cookie is `Secure` if the address starts with `https://`.

Each user then links an account of the provider once, under "Single sign-on" in the profile. This needs the current password, and so does unlinking. Nobody is linked by name or email, because users can enter any email address here. New users are still created by an administrator, and the provider decides nothing about their rights.

- Signing out ends the login here, not the one at the provider.
- Disabling someone at the provider does not end a login that already exists here, which can last a month, and does not stop the password. Disable the user in the administration, too.
- The provider may be on the local network and may use plain `http`, but then others in the network can read and change its answers. The server does not accept certificates of a private certificate authority.
- Links belong to the issuer. After a change of `OIDC_ISSUER`, users have to link their accounts again.
- If the provider is down, the server still starts, and signing in with a password works.

### Access from other origins

Changes that a web page of another origin sends with the login cookie are refused with status 403. Another port on the same host is another origin, too. This cannot be switched off: `CORS_ALLOW_ORIGIN` only decides which origins may use the API with a token (`Authorization: Bearer …`, from `POST /api/authentication_token`). Scripts and phone apps outside a browser need no setting.

**Updating from an earlier version of koillection-rs:** without `CORS_ALLOW_ORIGIN`, every origin was allowed. Now only `localhost` and `127.0.0.1` are, as in Legacy PHP. Set it if a web app on another origin uses the API, for example to `^https://app\.example\.com$`. The expression is not anchored and ignores case. Lookahead, lookbehind and backreferences are not supported, and a single `*` is not a valid expression.

### List fields in CSV imports

A CSV column can be imported as a `list` field, which Legacy PHP does not offer. The entries in a cell are separated by commas, and spaces around them are removed: `Ann, Bob`. If an entry contains a comma, write the cell as a JSON array: `["Herbert, Frank", "Asimov, Isaac"]`. In the CSV file itself, such cells are quoted and their quotes doubled, which spreadsheet programs do on their own. Blank entries are dropped.

### Deliberate differences from Legacy PHP

For security, koillection-rs differs from Legacy PHP in these points:

- **Address of a wish:** it may not have another scheme than `http` or `https`, because an address such as `javascript:…` runs code when someone clicks it. Creating or changing a wish with such a `url` is answered with status 422. Addresses without a scheme, such as `www.example.com` or `localhost:3000`, are still saved. Unsafe addresses that are already stored stay, and the other fields of these wishes can be edited. The web app links only addresses that start with `http://` or `https://` and shows all others as text.
- **Scraper headers:** they can contain access tokens. After a redirect, they are sent only to the same scheme, host and port as in the first address, or from `http` to `https` on the default ports of the same host.
- **Failed logins:** see [Limit for failed logins](#limit-for-failed-logins).
- **Web pages of other origins:** see [Access from other origins](#access-from-other-origins).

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
# During development: run only the test suites that your changes can affect (--dry-run only lists them)
just check-affected

# Before merging: run every suite on the final commit
just check-all

# Run full E2E test suite against Rust rewrite, on the stack of `just rust-up`
just test-rust

# The same tests on several stacks of their own at once, which is much faster
just test-rust-parallel

# The same with a development image, which builds much faster after an edit
just test-rust-dev

# Run full E2E test suite against Legacy PHP
just test-php

# Typecheck Playwright E2E TypeScript
just e2e-typecheck

# Verify Legacy PHP -> koillection-rs drop-in parity (DB + /uploads + JWT keys)
just test-drop-in

# Verify MySQL 8 -> PostgreSQL migration + koillection-rs boot & API parity
just test-mysql-migration

# Both build the production image. With `dev`, they use the development image instead
just test-drop-in dev
just test-mysql-migration dev

# Run the Nix flake checks / build a package in Docker
just nix-check
just nix-build koillection-server

# Empty the Nix cache volume, nix_koillection_cache (the next build starts from scratch)
just nix-gc
```

`check-affected` and `check-all` print the result of each suite and write the complete output to `target/check/`. The tests against Legacy PHP are not part of either, unless a change modifies them. `CONTRIBUTING.md` explains when to use which, and how agents record the runs with `task-tracker run`. Both need Python 3, [cargo-nextest](https://nexte.st) 0.9.143 or later (`cargo install --locked cargo-nextest`), and the free ports 8081, 8082 and 18082 when they run the drop-in and MySQL tests.

`test-rust-parallel` and `test-rust-dev` build the image, start their stacks, run the tests and remove everything again. They use no host ports and do not touch a stack started with `just rust-up`. Both accept Playwright arguments, for example `just test-rust-dev tests/rust/api/features.spec.ts`. The number of stacks is 4; set `E2E_STACKS` to change it. Docker needs about 8 GB of memory.

`all-pages.spec.ts` opens every page of the web app at the width of a phone. A new route has to be added to its list; `scripts/test_check.py` fails until then.

The development image (`docker build --build-arg BUILD=dev`) keeps its build folders between builds and optimises less. Use `test-rust-parallel`, which tests the production image, before merging.

The web app ships its own fonts, [Figtree](https://github.com/erikdkennedy/figtree) and [Cooper Hewitt](https://www.cooperhewitt.org/open-source-at-cooper-hewitt/cooper-hewitt-the-typeface-by-chester-jenkins/). Both are under the SIL Open Font License; the licence texts are next to the fonts in `crates/web/fonts/`. The files are the published fonts, only compressed as WOFF2.

Outside Docker and the Nix development shell, building the server needs the library [dav1d](https://code.videolan.org/videolan/dav1d) 1.3 or later and `pkg-config` (macOS: `brew install dav1d pkgconf`, Debian: `apt install libdav1d-dev pkg-config`), and on x86-64 also `nasm`. They are for AVIF images.

The Docker recipes and the Nix development shell set their own `APP_SECRET`. When you start the server in another way, set one yourself, for example `APP_SECRET=local-development cargo run -p koillection-server`.

When running Nix by hand, use `.` or `git+file:` as the flake reference, not `path:`. `path:` copies the whole folder, including `target/`, into the Nix store. Git references only see tracked files, so `git add` new files first.
