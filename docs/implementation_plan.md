# Koillection Rust Drop-In Replacement — Implementation Plan

> **Repository**: New sibling repository at `../koillection-rs` (alongside `/Users/mariuszrozycki/Workspace/koillection` as reference).  
> **Architecture**: Single Rust workspace (`crates/shared`, `crates/server`, `crates/web` + `e2e/`).  
> **Backend**: Rust, Axum, Tokio, SQLx (**PostgreSQL only** with 100% `koi_*` schema parity + MySQL/MariaDB→PostgreSQL migration CLI).  
> **Frontend**: Rust WASM using **Yew** (built with Trunk), decoupled SPA consuming `/api/*`.  
> **Execution Model**: **Strictly sequential** (one stage at a time, no parallel agent branches).

---

## Contribution Guidelines & Quality Gates

During development, every commit must pass formatting, linting, and all tests that `just check-affected` selects. Before a task is merged, its branch is squashed into a single commit and rebased onto `staging`, and that commit must pass every gate below (`just check-all`, which does not use the selection). `CONTRIBUTING.md` describes the steps.

1. **Formatting**:
   - `cargo fmt --all -- --check` must pass with zero diffs.
2. **Linting (Zero Warnings)**:
   - `cargo clippy --workspace --all-targets -- -D warnings` must pass with **zero warnings**.
   - `cargo clippy --target wasm32-unknown-unknown -p koillection-web -- -D warnings` must pass with **zero warnings** (from Stage 2 onward).
   - `#[expect(...)]` attributes are allowed **only** in rare cases where a lint cannot reasonably be satisfied; **every `#[expect(...)]` must include an inline comment immediately above it explaining why it is necessary**. Never use `#[allow(...)]` to silence clippy.
3. **Unit & Integration Tests**:
   - `cargo test --workspace` must pass 100% before merging; during development, the selected crates.
   - Add unit tests for all new domain logic (normalization, visibility cascade, cached-values tree math, search query building, scraper extraction/SSRF guard, import mapping/validation/ZIP security).
4. **E2E Regression Gate**:
   - All E2E tests listed in **"Tests Turning Green"** for the current stage **and all E2E tests from every previous stage** must pass against the Rust implementation, in the full run on the squashed and rebased commit. If `staging` moves again, the full run is repeated.
   - The tests against Legacy PHP are not part of verification. They must pass only when a change modifies the PHP test suite.
5. **No Test Weakening or Cheating**:
   - **Never** add `#[ignore]`, `.skip()`, `.fixme()`, loosen assertions, or delete/modify existing E2E test expectations to make a stage pass. If a test fails, fix the implementation (or, if a genuine bug in a Stage 1 test is discovered, prove it against the legacy PHP instance first and verify both pass). Not running unselected tests during development is not skipping.
6. **Database Parity Discipline**:
   - Never alter existing `koi_*` table names, column names, UUID `CHAR(36)` PK types, `koi_log.object_class` PHP FQCN values (`App\Entity\*`), relative upload paths (`uploads/...`, no leading slash), or JSON column schemas in ways that break compatibility with an existing Koillection v1.9.1 PostgreSQL database.
7. **User Exploration Is Non-Blocking**:
   - Each stage includes a **Playground** section describing what you can try out manually. This is strictly for your own visibility and understanding—it is **not** an acceptance gate blocking progression to the next stage.

---

## Workspace & E2E Architecture Overview

```text
../koillection-rs/
├── Cargo.toml                  # Workspace root
├── crates/
│   ├── shared/                 # Shared DTOs, Enums, IRI helpers, SearchNormalizer
│   ├── server/                 # Axum API server, SQLx Postgres, JWT, image/zip/scraper, Tokio workers, CLI
│   └── web/                    # Yew (WASM) SPA + Trunk.toml + CSS/assets
├── migrations/                 # Idempotent PostgreSQL koi_* schema baseline (compatible with existing v1.9.1 DBs)
├── e2e/                        # Playwright (TypeScript) E2E suite
│   ├── docker-compose.e2e.yml  # Spins up Postgres + either Legacy PHP or koillection-rs
│   ├── adapters/
│   │   ├── adapter.ts          # Common behavioral UI Page-Object interface
│   │   ├── legacy-php.ts       # Selectors & flows for Symfony/Twig/Materialize UI
│   │   └── yew-spa.ts          # Selectors & flows for Yew WASM UI
│   ├── tests/shared/           # Tests that run against both: api/ (Legacy API Platform contract), ui/ (user journeys using AppAdapter)
│   ├── tests/rust/             # Tests of koillection-rs only: api/, ui/
│   └── fixtures/               # Helpers: shared/ for all tests, rust/ for tests/rust/ only
└── Dockerfile                  # Production single-binary + WASM container
```

---

## Stage 1: Automated E2E Test Harness & Baseline Suite (Legacy PHP)

### Goal
Create the `../koillection-rs` repository with the complete automated E2E test suite and run it against a live Docker instance of the **existing PHP Koillection** codebase to establish a verified behavioral baseline.

### Work Items
- Initialize git repository at `../koillection-rs` with `e2e/` (Playwright + TypeScript) and `docker-compose.e2e.yml` supporting two profiles: `legacy-php` (builds from `../koillection`) and `rust-yew` (placeholder for Stage 2+).
- Implement DB reset / fixture helpers so each spec starts from a clean or known state, and standardize `e2e/` on a `BASE_URL` env var (supporting local dev on `http://localhost:8080` and Docker containers on port `80` / `FRANKENPHP_SERVER_NAME`).
- Implement **API E2E specs** (`e2e/tests/shared/api/`, target-agnostic — strictly testing the existing Legacy API Platform contract so they run identically on PHP and Rust; all `PATCH` requests send `Content-Type: application/merge-patch+json`):
  - `@api-auth`: `POST /api/authentication_token` (username-only auth, valid, invalid, missing — note that Legacy PHP's `api` firewall has no `user_checker` and does **not** reject `enabled = false`, so disabled-user rejection is tested in `@ui-auth` and, for koillection-rs only, in `@api-account-security` / `@ui-account-security`), unauthenticated 401 checks, public discovery endpoints (`GET /api`, `GET /api/docs`, `GET /api/index.json`).
  - `@api-users`: `GET /api/users`, `GET /api/users/{id}`, ownership isolation between two users.
  - `@api-collections`: CRUD (`PUT` merge semantics, `PATCH` with `application/merge-patch+json`, `skip_null_values: false`, Hydra pagination envelope), nested `parent`/`children`, `title` normalized search, `/collections/{id}/image` upload (multipart field `file`) and `"deleteImage": true` removal, visibility cascade. *(Template-linking via `itemsDefaultTemplate` is deferred to `@api-templates` in Stage 4.)*
  - `@api-items`: CRUD, `collection` relation, `name` normalized search, `/items/{id}/image` upload (multipart field `file`) and `"deleteImage": true` removal *(Stage 3 scope; item `tags` and `related_items` are tested in `@api-tags` / `@api-related-items` in Stage 5)*.
  - `@api-data`: CRUD on Collection & Item, all key types + validation errors, `/data/{id}/image` (field `fileImage`), `/data/{id}/file` (field `fileFile`), `/data/{id}/video` (field `fileVideo`), `/data/{id}/collection`, `/data/{id}/item`.
  - `@api-templates`, `@api-choice-lists`: CRUD for templates, fields (`/templates/{id}/fields`, `/fields/{id}/template`, `/collections/{id}/items_default_template`), and choice lists.
  - `@api-tags`, `@api-tag-categories`, `@api-related-items`: CRUD, `/tags/{id}/image` (field `file` + `"deleteImage": true`), `/tags/{id}/items`, `/items/{id}/tags`, `/tags/{id}/category`, normalized label filter, and item `tags` / `related_items` (owning-side API behavior).
  - `@api-wishlists`, `@api-wishes`: CRUD, nesting, image uploads (field `file` + `"deleteImage": true`). *(No search query params on Legacy `/api/wishlists` or `/api/wishes`.)*
  - `@api-albums`, `@api-photos`: CRUD, nesting, image uploads (field `file`; `"deleteImage": true` on `/api/albums` only — `Photo` has no `deleteImage` property on Legacy `/api/photos`). *(No search query params on Legacy `/api/albums` or `/api/photos`.)*
  - `@api-loans`, `@api-inventories`, `@api-logs`: Loans CRUD + `/loans/{id}/item`; Inventories **`GET` / `GET` collection / `DELETE` only** (matching Legacy PHP, which has no `POST /api/inventories`); Logs read-only (`GET` / `GET` collection, checking `App\Entity\*` `objectClass` and `objectDeleted`). *(Note: `DisplayConfiguration` has `operations: []` in Legacy PHP, so it is tested via UI specs rather than `@api-*`.)*
  - `@api-metrics`: `/api/metrics` **`404 Not Found`** when disabled (Legacy `AccessDeniedListener` converts `AccessDeniedHttpException` to `404`); toggles `enable-metrics = '1'` via the DB fixture helper (so it does not depend on Admin UI) and verifies `text/plain` Prometheus format, unprefixed metric names, and `_total` counters (including `used_disk_space_bytes_total`).
- Implement `AppAdapter` interface + `LegacyPhpAdapter` and **Playwright UI E2E specs** (`e2e/tests/shared/ui/`):
  - `@ui-auth` (first-connection admin creation, login by username & email, disabled user rejected, logout)
  - `@ui-collections`, `@ui-items` (nested collections, root index display config, item CRUD, image upload, grid/list toggle, sorting including reserved labels)
  - `@ui-data`, `@ui-templates`, `@ui-signatures` (typed data, templates, choice lists, signatures gallery)
  - `@ui-tags` (tags, categories, symmetric related items in UI, batch tagging)
  - `@ui-wishlists`, `@ui-albums` (wishlists, wish reordering, wish→collection transfer, photo albums)
  - `@ui-loans`, `@ui-inventories`, `@ui-history`, `@ui-sharing` (lending/returning, inventory creation & checklist, history log, `/user/{username}` profile-level `User.visibility` gate + public vs. internal vs. private visibility — `@ui-sharing` sets `koi_user.visibility` via the DB fixture helper so it does not depend on Stage 11's Settings UI, while UI toggling of profile visibility is tested in `@ui-profile-settings`)
  - `@ui-search`, `@ui-advanced-search`, `@ui-statistics` (quick search, saved multi-block search, stats page)
  - `@ui-exports`, `@ui-imports` (CSV/ZIP/printable exports; CSV + optional separate images-only ZIP import wizard)
  - `@ui-scraping` (**uploaded HTML & JSON file** positive scraping tests for HTML XPath & JSON JMESPath — bypassing URL fetching because Legacy PHP's SSRF guard unconditionally blocks loopback/Docker-bridge private IPs — plus a local Docker mock HTTP server used specifically to assert **SSRF private-IP rejection**)
  - `@ui-profile-settings`, `@ui-admin` (profile/settings/theme/visibility/feature toggles, instance flags overriding user toggles, admin users/config/disk quota/cache refresh)
- Run full E2E suite against `legacy-php` and confirm 100% green.

### Tests Passing After Stage 1
- **On Legacy PHP**: 100% of `@api-*` and `@ui-*` suites.
- **On Rust**: N/A (not yet created).

---

## Stage 2: Rust Workspace, PostgreSQL Schema Parity, Auth & Yew App Shell

### Goal
Bootstrap the Rust workspace (`shared`, `server`, `web`), establish 100% PostgreSQL `koi_*` schema parity, implement authentication & user identity, and serve the initial Yew WASM application.

### Work Items
- **Workspace**: Set up `crates/shared`, `crates/server`, `crates/web` (Yew + `yew-router` + Trunk), and `docker-compose.e2e.yml` `rust-yew` profile. Generate time-ordered **UUID v7** (`Uuid::now_v7()`) RFC 4122 strings (`CHAR(36)`) for all newly created entities.
- **PostgreSQL Schema**: Create fully idempotent SQL migrations (`CREATE TABLE/INDEX IF NOT EXISTS`) reproducing all **25 entity `koi_*` tables + 2 join tables (`koi_item_tag`, `koi_item_related_item`) = 27 `koi_*` tables**, matching `../koillection/migrations/Postgresql/` and tolerating existing `doctrine_migration_version` / `doctrine_messenger_message` tables in live v1.9.1 databases. Seed the **8 default `koi_configuration` rows** idempotently (`INSERT ... ON CONFLICT (label) DO NOTHING`): `enable-scraping = '1'`, `enable-import = '1'`, and `NULL` for the remaining 6 keys (`thumbnails-format`, `custom-light-theme-css`, `custom-dark-theme-css`, `enable-metrics`, `app-name`, `app-logo`).
- **Auth & Security (`crates/server`)**:
  - Password hashing/verification compatible with existing PHP hashes (`$2y$` bcrypt + `$argon2id$`).
  - RS256 JWT signing/verification supporting **passphrase-encrypted PKCS#8 RSA PEM keys** (`pkcs8` + `rsa`) using `JWT_SECRET_KEY`, `JWT_PUBLIC_KEY`, `JWT_PASSPHRASE` (handling legacy `%kernel.project_dir%/config/jwt/...` path placeholders and auto-generating an encrypted keypair if absent).
  - Endpoints:
    - `POST /api/authentication_token` (authenticates by **`username` only** — matching Legacy API Platform parity. Unlike Legacy PHP it also refuses `enabled = false`, with the same `401 Invalid credentials.` as a wrong password; this is tested in the Rust-only `@api-account-security` rather than Stage 1's dual-target `@api-auth`).
    - `POST /api/auth/login` (SPA login accepting **username or email**, rejecting `enabled = false`).
    - `POST /api/auth/first-connection` (allowed **only when 0 users exist**; creates `ROLE_ADMIN` with its 3 root `DisplayConfiguration`s; **no public `/register` endpoint** — Koillection is private by default).
    - `POST /api/auth/refresh`, `GET /api/auth/status`, `GET /api/users`, `GET /api/users/{id}`.
    - Token validity (stricter than Legacy PHP): every accepted token goes through one check. The user must be enabled, and the token's `pwf` claim (truncated SHA-256 of the stored password hash) must match, so disabling a user or changing their password by any means ends their logins. Tokens issued by Legacy PHP (no `sub`, lifetime up to 1 h) stay valid until they expire but cannot be refreshed; other tokens without `pwf` are refused.
    - Public API discovery/docs: `GET /api`, `GET /api/docs`, `GET /api/index.{html,json,jsonld}`, `application/vnd.openapi+json`, and JSON-LD `@context` routes.
  - Update `koi_user.last_date_of_activity` on authenticated requests (matching `ActivityListener`).
  - API Platform 5 serialization & ownership semantics: `Accept` content negotiation (`application/ld+json` with **unprefixed** Hydra keys `member`, `totalItems`, `view`, `first`, `last`, `next`, `previous` defaulting to 30/page, and unprefixed error fields `description`, `violations`, `status`, `detail`, `title`, `type`; plus plain `application/json`), `skip_null_values: false`, `standard_put: false` (PUT merges omitted fields), custom `PATCH` extractor accepting **both `application/merge-patch+json` and `application/json`**, and cross-user subresource `GetCollection` queries filtered by `owner_id` (returning `200 OK` with `totalItems: 0, member: []` rather than `404`, while single-item `Get` endpoints return `404`).
  - CORS, security headers, `/uploads/*` static handler with `Content-Security-Policy: default-src 'none'; sandbox`, and `/` healthcheck serving the Yew SPA (listening on `8080` in local dev, configurable via `FRANKENPHP_SERVER_NAME` / port env var).
- **Yew Shell (`crates/web`)**:
  - Router, Auth state/token storage, API client with IRI helper.
  - First-connection admin setup page, Login page (username or email), Logout, authenticated layout shell (navigation sidebar, topbar, placeholder dashboard).
- **E2E Adapter**: Create `e2e/adapters/yew-spa.ts` implementing auth flows.

### Tests Turning Green on Rust
- `@api-auth`, `@api-users`, `@ui-auth`.

### Playground: What You Can Try Out
- Start `koillection-rs` locally (with PostgreSQL) and open `http://localhost:8080`.
- Complete the **First Connection** form to create your admin user, log out, and log back in using either username or email.
- Test `POST /api/authentication_token`, `GET /api/docs`, and `GET /api/users` with `curl` using both `Accept: application/json` and `Accept: application/ld+json`.

---

## Stage 3: Collections, Items, Display Configurations, Uploads & Cached Values

### Goal
Deliver the core collection-management experience end-to-end: nested collections, items, image uploads with thumbnails, display configurations (both per-collection and root index), cascading visibility, and materialized `cached_values`.

### Work Items
- **`crates/shared`**: `Visibility`, `DisplayMode`, `SortingDirection`, `ReservedLabel` (`koi-number-of-items`, `koi-number-of-children`, `koi-quantity`), `SearchNormalizer` (Hiragana→Katakana + Unicode case-folding + NFD strip `\p{Mn}` + NFC), Collection/Item/DisplayConfiguration DTOs.
- **`crates/server`**:
  - Full `/api/collections` (CRUD + `/children`, `/parent`, `/items`, `/image` using multipart field `file`; includes `"itemsDefaultTemplate": null` per `skip_null_values: false`), `/api/items` (CRUD + `/collection`, `/image` using multipart field `file`), plus SPA-only endpoints for editing `DisplayConfiguration` (including `User`'s 3 root display configs: `collectionsDisplayConfiguration`, `wishlistsDisplayConfiguration`, `albumsDisplayConfiguration`, and custom section heading `DisplayConfiguration.label`). Note that on Legacy `/api/*`, `childrenDisplayConfiguration` and `itemsDisplayConfiguration` are serialized and accepted as **inline embedded objects** (not IRI links) **only on `/api/collections`** (including `columns` and `showItemQuantities`); `Album`, `Wishlist`, and `Tag` do not expose `*DisplayConfiguration` on Legacy `/api/*` and are edited via SPA-only endpoints.
  - Additive SPA query params: `?parent=null`, `?include=...`, `?sort=...&direction=...` (supporting reserved labels), pagination.
  - Auto-assign random hex `color` when null on create (`ColorListener` parity: **6-char hex WITHOUT `#`** for `koi_collection.color` `VARCHAR(6)`) and sequential item name auto-guessing (`GET /api/collections/{id}/guess-item-name`, matching `ItemNameGuesser`).
  - Upload service:
    - Store **relative paths without a leading slash**: `uploads/{user_id}/{20-char}.{ext}` (served over HTTP at `/uploads/...`).
    - Support `"deleteImage": true` in `PUT`/`PATCH` payloads (unlinking image + thumbnails from disk and nulling DB columns) and unlink all uploaded files/thumbnails from disk on entity deletion (`UploadListener::postRemove` parity).
    - Extension allowlist (`.bin` fallback), disk quota validation (`disk_space_allowed`), `200×200` cover crop.
    - Thumbnail generation parity (`ThumbnailGenerator`): apply **EXIF orientation rotation**, generate `300px` (`_small`) and `600px` (`_large`) thumbnails in configured format (JPEG/PNG/WebP/AVIF — verify AVIF codec availability in build), and **skip (store `null`)** when `width <= thumbnailWidth` OR generated thumbnail size `>=` original file size.
  - Cascading `visibility` → `parent_visibility` → `final_visibility` updater and **parent-cycle validation** (`422 Unprocessable Entity` if `parent` is self or any descendant, preventing cycles in visibility cascades and `CachedValuesCalculator`).
  - `CachedValuesCalculator` updating `cached_values` JSON (`counters` & `prices` by visibility) on mutations.
  - `koi_log` (`create`/`delete`) recording using **PHP FQCNs** (`App\Entity\Collection`, `App\Entity\Item`, etc.) in `object_class`, updating `object_deleted = true` across all prior log rows for `object_id` on delete, and `seen_counter` incrementing.
- **`crates/web` (Yew)**:
  - Root Collections page (with root display config edit) & nested Collection detail page with breadcrumbs, custom section labels, child collections, and items.
  - Grid view & List view driven by `DisplayConfiguration`, plus DisplayConfiguration edit drawer/page.
  - Collection & Item Create/Edit/Delete forms (with auto-guessed item name suggestion, image upload/preview/delete, and lightbox).
- Extend `YewSpaAdapter` for collections & items.

### Tests Turning Green on Rust
- `@api-collections`, `@api-items`, `@ui-collections`, `@ui-items` (+ all Stage 2 tests).

### Playground: What You Can Try Out
- Create a hierarchy of nested collections with custom cover images and auto-assigned/custom colors.
- Add items with quantities, descriptions, and cover photos; verify EXIF-rotated thumbnails load in Grid view and full images open in the lightbox.
- Edit both the root Collections display config and individual collection display configs to switch between Grid/List views, sort by reserved labels (`Number of items`, `Quantity`), and customize section headings.

---

## Stage 4: Custom Metadata (`Datum`), Templates, Choice Lists & Signatures

### Goal
Enable Koillection's signature flexibility: all 18 typed custom metadata fields on items and collections, reusable Templates & Choice Lists, and the Signatures gallery.

### Work Items
- **`crates/server`**:
  - Full `/api/data` CRUD + `/collections/{id}/data`, `/items/{id}/data`, `/data/{id}/collection`, `/data/{id}/item`, and multipart uploads using exact Legacy field names: `/data/{id}/image` (`fileImage`), `/data/{id}/file` (`fileFile`, preserving `original_filename`), `/data/{id}/video` (`fileVideo`). Unlink associated media files on datum deletion.
  - Strict type-specific validation for all 18 `DatumType` variants (`text`, `textarea`, `markdown`, `country`, `date`, `rating` 1–10, `number`, `price` + currency, `link`, `list`, `choice-list`, `checkbox`, `image`, `sign`, `video`, `file`, `section`, `blank-line`) + unique label per parent.
  - Price rollup into `Collection.cached_values.prices` and sorting items by custom `Datum` values.
  - Full `/api/templates`, `/api/fields` (+ `/templates/{id}/fields`, `/fields/{id}/template`, `/collections/{id}/items_default_template`), `/api/choice_lists`.
  - Helper endpoints: `/api/signatures`, `/api/collections/{id}/common-fields`, `/api/collections/{id}/collection-fields`.
- **`crates/web` (Yew)**:
  - Dynamic Datum builder/editor on Item & Collection forms (add/reorder/remove fields, load from Template, load common fields from collection, load collection fields).
  - Rich Datum display components (Markdown rendering, star ratings, formatted prices/dates/countries, video/file download, image lightbox).
  - Templates CRUD UI (with ordered Field builder), Choice Lists CRUD UI, and Signatures gallery page (`/signatures`).
- Extend `YewSpaAdapter` for data, templates, choice lists, and signatures.

### Tests Turning Green on Rust
- `@api-data`, `@api-templates`, `@api-choice-lists`, `@ui-data`, `@ui-templates`, `@ui-signatures` (+ all prior tests).

### Playground: What You Can Try Out
- Create a Choice List (e.g., "Condition": Mint, Good, Fair) and a Template (e.g., "Book" with Author, Rating, Price, Condition, Cover Scan).
- Set the template as a collection's default template, add new items, and see fields pre-populated automatically.
- Add a `sign` (signature) datum to an item and browse it in the **Signatures** gallery.

---

## Stage 5: Tags, Tag Categories, Related Items & Batch Tagging

### Goal
Add cross-collection organization via tags, color-coded tag categories, related items, and batch tagging.

### Work Items
- **`crates/server`**:
  - Full `/api/tags` CRUD (+ `/tags/{id}/image` using multipart field `file` & `"deleteImage": true`, `/tags/{id}/items`, `/items/{id}/tags`, `/tag_categories/{id}/tags`, `/tags/{id}/category`), `/api/tags/unused` (`DELETE`), `/api/tags/autocomplete`.
  - Full `/api/tag_categories` CRUD (`koi_tag_category.color` is `VARCHAR(7)`: API create with `color: null` auto-assigns a 6-char hex without `#` via `ColorPicker`, while the UI color picker submits 7-char `#rrggbb` — both are valid).
  - Related items preserving Legacy asymmetry:
    - `GET /api/items/{id}/related_items` returns **only the owning side** (`relatedItems`) for exact API Platform parity.
    - SPA `?include=all_related_items` (or dedicated endpoint) returns the **symmetric union** of `relatedItems` and `relatedTo` (`getAllRelatedItems()` parity).
  - `/api/items/autocomplete` and `POST /api/collections/{id}/batch-tagging`.
- **`crates/web` (Yew)**:
  - Tags index (grouped/colored by category, delete unused tags button), Tag detail page (with its own `DisplayConfiguration`), Tag & TagCategory CRUD.
  - Autocomplete tag input and related-items picker on Item forms (displaying symmetric related items on Item detail).
  - Batch Tagging page/modal on collections.
- Extend `YewSpaAdapter` for tags & categories.

### Tests Turning Green on Rust
- `@api-tags`, `@api-tag-categories`, `@api-related-items`, `@ui-tags` (+ all prior tests).

### Playground: What You Can Try Out
- Create color-coded Tag Categories and Tags, assign tags to items via autocomplete, and link related items together (verifying the relation shows on both items in the UI).
- Open a Collection and use **Batch Tagging** to apply tags to all items in the collection at once.

---

## Stage 6: Wishlists, Wishes, Albums & Photos

### Goal
Implement the two remaining collection-adjacent domains: nested Wishlists with sortable/transferable Wishes, and nested Photo Albums.

### Work Items
- **`crates/server`**:
  - Full `/api/wishlists` CRUD (+ `/children`, `/parent`, `/wishes`, `/image` field `file` & `"deleteImage": true`, `cached_values`, parent-cycle `422` validation, auto-color **6-char hex WITHOUT `#`** for `VARCHAR(6)`, root `wishlistsDisplayConfiguration`), `/api/wishes` CRUD (+ `/wishlist`, `/image` field `file` & `"deleteImage": true`), `POST /api/wishlists/{id}/sort-wishes`, `POST /api/wishes/{id}/transfer` (converts a Wish into an Item in a target Collection — **reuses `image` and `image_small_thumbnail` on the new Item and nulls them on the Wish BEFORE deleting the Wish** so post-delete file cleanup does not unlink the image from disk or hit `UNIQUE` conflicts).
  - Full `/api/albums` CRUD (+ `/children`, `/parent`, `/photos`, `/image` field `file` & `"deleteImage": true`, `cached_values`, parent-cycle `422` validation, auto-color **6-char hex WITHOUT `#`** for `VARCHAR(6)`, root `albumsDisplayConfiguration`), `/api/photos` CRUD (+ `/album`, `/image` field `file`).
- **`crates/web` (Yew)**:
  - Wishlists tree & detail pages, Wish CRUD with price/currency/URL/comment, drag-and-drop or up/down wish reordering, and "Transfer to Collection" flow.
  - Albums tree & detail pages, Photo CRUD (`title`, `comment`, `place`, `takenAt`, image) with gallery lightbox.
- Extend `YewSpaAdapter` for wishlists & albums.

### Tests Turning Green on Rust
- `@api-wishlists`, `@api-wishes`, `@api-albums`, `@api-photos`, `@ui-wishlists`, `@ui-albums` (+ all prior tests).

### Playground: What You Can Try Out
- Create nested Wishlists, add Wishes with prices and URLs, reorder them, and transfer a purchased Wish directly into a Collection as an Item.
- Create nested Photo Albums, upload photos with dates/locations, and browse them in the lightbox.

---

## Stage 7: Loans, Inventories, History & Public/Internal Sharing

### Goal
Add item lending, physical inventory audits, activity history, and read-only public/internal profile sharing (`/user/{username}/...`).

### Work Items
- **`crates/server`**:
  - Full `/api/loans` CRUD (+ `/items/{id}/loans`, `/loans/{id}/item`, `POST /api/loans/{id}/return`).
  - `/api/inventories`: Legacy `GET`, `GET/{id}`, `DELETE/{id}` plus SPA `POST /api/inventories` and `POST /api/inventories/{id}/check` updating `koi_inventory.content` JSON snapshot.
  - `/api/logs` (`GET` paginated & filterable by type/object class, returning `App\Entity\*` `objectClass` and `objectDeleted`).
  - Public/Shared API namespace `/api/shared/{username}/*`:
    - **First gate on `koi_user.visibility`**: return `404` if the target user's visibility is `private`, or if `internal` and the viewer is unauthenticated.
    - Apply `VisibilityFilter` (`final_visibility = 'public'` for anonymous; `IN ('public', 'internal')` for authenticated viewers) across collections, collection items, items, tags, tag items, wishlists, albums, and signatures.
- **`crates/web` (Yew)**:
  - Loans page (active vs. returned loans, quick "Mark Returned") and "Lend Item" action on Item detail.
  - Inventory creation (choose collections) and interactive checklist view with live check/uncheck persistence.
  - History timeline page (`/history`).
  - Complete Public/Shared routes: `/user/{username}`, `/user/{username}/collections`, `/user/{username}/collections/{id}`, `/user/{username}/collections/{id}/items`, `/user/{username}/items/{id}`, `/user/{username}/tags`, `/user/{username}/tags/{id}`, `/user/{username}/tags/{tagId}/items/{itemId}`, `/user/{username}/wishlists`, `/user/{username}/wishlists/{id}`, `/user/{username}/albums`, `/user/{username}/albums/{id}`, `/user/{username}/signatures` (read-only UI).
- Extend `YewSpaAdapter` for loans, inventories, history, and sharing.

### Tests Turning Green on Rust
- `@api-loans`, `@api-inventories`, `@api-logs`, `@ui-loans`, `@ui-inventories`, `@ui-history`, `@ui-sharing` (+ all prior tests).

### Playground: What You Can Try Out
- Lend an item to a friend, view it under **Loans**, and mark it returned.
- Start a new **Inventory** audit of a collection and check off items.
- Open an incognito window and navigate to `http://localhost:8080/user/<your-username>` to verify profile-level `User.visibility` gating and `public` vs. `internal` vs. `private` filtering.

---

## Stage 8: Quick Search, Advanced Saved Searches & Statistics

### Goal
Deliver accent/kana-insensitive global search, the visual multi-block Advanced Item Search builder with saved searches, and the Statistics dashboard (including shared views).

### Work Items
- **`crates/server`**:
  - `/api/search` & `/api/search/autocomplete` (and `/api/shared/{username}/search*`) querying `normalized_*` columns across collections, items, tags, albums, wishlists, and optionally `koi_datum.normalized_value`.
  - `/api/advanced-searches` CRUD + execution (`POST /api/advanced-searches/execute`): dynamically builds parameterized PostgreSQL queries for `SearchBlock` (`AND`/`OR`) and `SearchFilter` (name, collection, tag, datum with `=`, `!=`, `contains`, `not contains`, `>`, `>=`, `<`, `<=` using `CAST` for numbers/ratings/dates, `exists`, `does not exist`, `empty`, `not empty`).
  - `/api/statistics` (and `/api/shared/{username}/statistics`): entity counters, daily item-creation calendar heatmap, collection hierarchy tree JSON, item evolution series, and activity distributions by hour, weekday, month-day, and month.
- **`crates/web` (Yew)**:
  - Topbar global search with live autocomplete dropdown + full Search Results page + `/user/{username}/search`.
  - Advanced Item Search query builder (nested AND/OR blocks, dynamic operator/value inputs per datum type) + Saved Searches list.
  - Statistics dashboard (`/statistics` and `/user/{username}/statistics`) rendering the calendar heatmap, collection tree, bar charts, and evolution line chart.
- Extend `YewSpaAdapter` for search & statistics.

### Tests Turning Green on Rust
- `@ui-search`, `@ui-advanced-search`, `@ui-statistics` (+ all prior tests).

### Playground: What You Can Try Out
- Search with accents/mixed case in the topbar and see instant autocomplete suggestions.
- Build a multi-condition **Advanced Search** (e.g., Rating `>= 8` AND Tag `= Sci-Fi`), save it, and re-run it.
- Open **Statistics** (both logged-in and on `/user/<username>/statistics`) to explore your collection tree, calendar heatmap, and activity charts.

---

## Stage 9: Tools — Exports & Async Bulk Imports

### Goal
Implement all data export formats and the asynchronous CSV + optional images-ZIP bulk-import pipeline powered by an in-process Tokio background worker.

### Work Items
- **`crates/server`**:
  - Exports: `GET /api/exports/csv` (item ID, name, collection title), `GET /api/exports/images` (streaming ZIP of `uploads/{user_id}`), `GET /api/exports/printable-list` (structured tree for printable view).
  - Async Imports (gated by both instance `enable-import` and user `import_feature_enabled`, returning 403 when disabled):
    - `POST /api/collections/{id}/imports/upload`: accepts **two separate file inputs** — a required CSV file and an **optional separate ZIP archive containing images only** (matching `ImportController` / `ImportDraftManager`).
    - Hardened ZIP extraction (`ImportArchiveReader` parity): enforce ZIP-bomb protection (`MAX_DECOMPRESSION_RATIO = 2`), path-traversal rejection, image MIME validation, and `MAX_DIMENSION = 8000`px.
    - `PUT /api/collections/{id}/imports/{draftId}/mapping`, `GET .../preview` (validation + duplicate detection), `GET .../image?name=...`, `POST .../execute` (persists `koi_import` row and enqueues job to an in-process Tokio worker).
    - `GET /api/imports` (status, `processed_rows`/`total_rows`, `imported_items`, `errors`).
    - Hourly `tokio::time::interval` background task cleaning up expired temporary import files.
- **`crates/web` (Yew)**:
  - Tools page with CSV download, Images ZIP download, and Printable List view (`window.print()`).
  - 4-step Import Wizard (Upload CSV + optional images ZIP → Map Columns → Preview & Select Rows → Import Status tracker).
- Extend `YewSpaAdapter` for exports & imports.

### Tests Turning Green on Rust
- `@ui-exports`, `@ui-imports` (+ all prior tests).

### Playground: What You Can Try Out
- Open **Tools** and export your collections as CSV, Printable List, or a ZIP of all uploaded images.
- Upload a CSV (and optionally a separate ZIP of images) to a collection, map columns to custom Datum fields, preview duplicates, run the async import, and watch progress complete under **Imports**.

---

## Stage 10: Custom Web & JSON Scraping Engine

### Goal
Implement Koillection's user-configurable HTML (XPath) and JSON (JMESPath) scraping engine with full SSRF protection. Pages are not rendered in a browser, unlike in Legacy PHP.

### Work Items
- **`crates/server`**:
  - `/api/scrapers` CRUD (gated by both instance `enable-scraping` and user `scraping_feature_enabled`, returning 403 when disabled): supports `item`, `collection`, `wish` scrapers, `urlPattern` (auto-matching URLs to scrapers), `namePath`, `imagePath`, `pricePath` (for wishes), ordered `Path`s (enforcing `AVAILABLE_FOR_SCRAPING` / `AVAILABLE_FOR_ITEM_SCRAPING` type restrictions), custom `headers`, and JSON export/import of scraper definitions.
  - `POST /api/scrapers/{id}/scrape` (accepts URL or uploaded HTML/JSON file):
    - **SSRF Guard**: Allow `http`/`https` only; resolve DNS and reject private/loopback/link-local IPv4 & IPv6 ranges before connecting (and on every redirect).
    - **HTML Scraper**: Fetches via `reqwest` (no JavaScript rendering), strips `<script>`, `<template>`, `<noscript>`, evaluates `#XPath#` templates.
    - **JSON Scraper**: Fetches via `reqwest` (with custom headers & timeouts), evaluates `#JMESPath#` templates via `jmespath` crate.
    - **Post-processing** (`ContentScraper` parity): relative-URL resolution (`guessHost`) for scraped images/links and country alpha2/alpha3/name matching.
  - Unit/integration tests covering live HTTP scraping (via an injectable test transport) plus SSRF rejection.
- **`crates/web` (Yew)**:
  - Scrapers management UI (Item/Collection/Wish scrapers, URL pattern, XPath/JMESPath path rows, custom headers, export/import JSON).
  - "Scrape" panel integrated into Item, Collection, and Wish creation/edit forms (auto-selecting scraper via `urlPattern`, populating fields, and downloading scraped images).
- Extend `YewSpaAdapter` for scraping.

### Tests Turning Green on Rust
- `@ui-scraping` (+ all prior tests).

### Playground: What You Can Try Out
- Create an HTML or JSON scraper with `#...#` extraction paths (or import an existing Koillection scraper JSON file).
- Open "Add Item" and scrape a webpage or uploaded HTML/JSON file to auto-fill the item name, image, and custom fields.

---

## Stage 11: Profile, Settings, i18n, Branding, Admin Panel & Prometheus Metrics

### Goal
Complete all user preferences, internationalization, custom branding/theming, the Admin console, error persistence, and Prometheus metrics.

### Work Items
- **`crates/server`**:
  - Profile & Settings: `PATCH /api/me` (username, email and password — the last two need `currentPassword`, unlike Legacy PHP — avatar upload/delete, **`visibility`**, currency, locale, timezone, date format, first day of week, theme, 10 per-user feature toggles, search/grid prefs). Enforce instance flags (`enable-scraping`, `enable-import`) overriding per-user toggles.
  - Global Configuration & Branding: `GET /api/config/public` (app name, logo stored at `uploads/branding/{20-char}.{ext}`, custom CSS, instance feature flags), `GET /manifest.json` (PWA manifest with generated logo sizes `16`–`512`).
  - Admin endpoints (`ROLE_ADMIN` guard):
    - `GET /api/admin/dashboard` (counts, disk usage, current version; unlike Legacy PHP, no check for a newer release).
    - `/api/admin/users` full CRUD + `disk_space_allowed` + `enabled` + `roles` + `last_date_of_activity`. Admins cannot disable their own account or remove their own admin role, so an enabled admin always remains; background exports and imports of a disabled user do not run. On `DELETE /api/admin/users/{id}`: forbid deleting any user with `ROLE_ADMIN`, null `collections_display_configuration_id` / `wishlists_display_configuration_id` / `albums_display_configuration_id` on `koi_user` **before** deleting the user (avoiding the circular FK with `koi_display_configuration.owner_id`, matching `UserListener::preRemove`), and remove the user's `uploads/{user_id}/` directory from disk.
    - `GET`/`PUT /api/admin/configuration` (`app-name`, `app-logo`, `thumbnails-format`, `custom-light-theme-css`, `custom-dark-theme-css`, `enable-metrics`, `enable-scraping`, `enable-import`).
    - `GET /api/admin/errors`, `GET /api/admin/errors/{id}` (wired to a `tracing` layer matching `DatabaseHandler.php`: for `level >= 500`, deduplicate by `message` — inserting into `koi_error` or incrementing `count` and updating `last_occurrence_at`).
    - `POST /api/admin/refresh-caches`, `GET /api/admin/export/images`.
  - Metrics: `GET /api/metrics` matching [MetricsController.php](file:///Users/mariuszrozycki/Workspace/koillection/src/Api/Controller/MetricsController.php) **verbatim** — returns **`404 Not Found`** when `enable-metrics != '1'` (matching `AccessDeniedListener`), and otherwise `Content-Type: text/plain`, **no** `koillection_` prefix, `_total` suffix on all counters (including `used_disk_space_bytes_total` and `available_disk_space_bytes_total`).
- **`crates/web` (Yew)**:
  - Profile & Settings pages (profile visibility toggle, theme switcher: light/dark/browser, feature toggles disabled when turned off at instance level, locale selector).
  - i18n loader supporting Koillection's translation catalogs (English + French + community locales).
  - Admin Panel UI (Dashboard with the current version, Users with last activity & disk quotas, Configuration/Branding, Error Log viewer, Refresh Caches, Global Image Export).
- Extend `YewSpaAdapter` for profile, settings, and admin.

### Tests Turning Green on Rust
- `@api-metrics`, `@ui-profile-settings`, `@ui-admin` (+ all prior tests — **100% of the Stage 1 E2E suite now passes on Rust**).

### Playground: What You Can Try Out
- Switch between Light/Dark/Browser themes, toggle your profile visibility in **Settings**, change locale/currency, and toggle features on/off.
- Open **Admin**, upload a custom app logo, inject custom CSS, create a second user with a disk quota, enable metrics, and inspect `http://localhost:8080/api/metrics`.

---

## Stage 12: CLI Maintenance Tools, MySQL→PostgreSQL Migrator & Production Docker Drop-In

### Goal
Deliver operational parity for production self-hosting: CLI maintenance subcommands, a MySQL/MariaDB→PostgreSQL data migration tool, and a single-container drop-in Docker image.

### Work Items
- **CLI Subcommands (`koillection-rs <subcommand>`)**:
  - `serve` (default: runs idempotent migrations, ensures JWT keypair, runs `refresh-cached-values`, starts HTTP server + background import worker + hourly cleanup scheduler).
  - `refresh-cached-values` (recomputes `cached_values` for all users' collections, albums, wishlists).
  - `regenerate-thumbnails` (regenerates `_small`/`_large` thumbnails in the configured format).
  - `regenerate-logs` (rebuilds `koi_log` entries with `App\Entity\*` `object_class`).
  - `clean-up` (removes orphaned files in `uploads/` not referenced in DB — explicitly including `koi_datum.video` and `koi_configuration` `app-logo` JSON paths in `uploads/branding/` so videos and logos are never mistakenly deleted).
  - `migrate-from-mysql <mysql-url> <postgres-url>` (matching `MigrateFromMysqlCommand.php`: inside a Postgres transaction, **drop all FKs on Postgres** to handle the `koi_user` ↔ `koi_display_configuration` cycle and self-referential `parent_id` FKs, truncate tables, batch-copy all tables with MySQL→Postgres type conversion e.g. `TINYINT(1)` → `BOOLEAN`, reset sequences, recreate all FKs, and validate row counts).
- **Production `Dockerfile`**:
  - Multi-stage build (Rust backend + `trunk build --release` Yew WASM assets + AVIF codec support if needed).
  - Full drop-in environment variable compatibility: `APP_SECRET`, `JWT_PASSPHRASE`, `JWT_SECRET_KEY`, `JWT_PUBLIC_KEY`, `DB_NAME`, `DB_HOST`, `DB_PORT`, `DB_USER`, `DB_PASSWORD`, `PUID`/`PGID`, `CORS_ALLOW_ORIGIN`, `UPLOAD_MAX_FILESIZE`, and `FRANKENPHP_SERVER_NAME` (parsed for `:PORT` listening port, defaulting to `:80`; **HTTP-only in Rust**, documenting that TLS/HTTPS termination is handled by an external reverse proxy), while gracefully tolerating legacy `DB_DRIVER`/`DB_VERSION`.
  - Exposes `80`, mounts `/uploads`, runs `refresh-cached-values` on startup, and preserves the `HEALTHCHECK`.
- **Drop-In Parity Verification**:
  - Integration test: populate a PostgreSQL database using the **legacy PHP** app (via Stage 1 E2E), stop PHP, boot **`koillection-rs` Docker image against that exact PostgreSQL DB + `/uploads` volume**, and verify existing user login (existing PHP password hash + encrypted JWT key), existing collections/items/images/data/logs, and full E2E pass.
  - Integration test: run `migrate-from-mysql` from a MySQL Koillection DB to PostgreSQL and verify `koillection-rs` boots and serves the migrated data cleanly.

### Tests Turning Green on Rust
- **100% of `@api-*` and `@ui-*` E2E tests** running against the production Docker container + **Legacy DB Drop-In Test** + **MySQL→PostgreSQL Migration Test**.

### Playground: What You Can Try Out
- Point the `koillection-rs` Docker container at a copy of an existing Koillection PostgreSQL database (or migrate a MySQL database first with `migrate-from-mysql`) and `/uploads` volume, log in with your existing credentials, and verify everything works seamlessly as a drop-in replacement.
