# Koillection Architecture, Features & Use-Cases Analysis

> **Target Codebase**: `benjaminjonard/koillection` **v1.9.1**  
> **Purpose**: Technical baseline and jumping-off point for designing and building a **Rust drop-in replacement**.

---

## 1. Executive Summary: Backend/Frontend Separation

**Short answer: No — the web frontend is NOT cleanly separated from the backend API. The web application is a traditional Server-Side Rendered (SSR) monolith that serves ready HTML pages, with a separate REST API bolted on in parallel for external clients.**

Specifically, Koillection has **two distinct HTTP surfaces** running in the same Symfony application:

1. **Primary Web Application (`src/Controller/`, `templates/`, `assets/`) — Tightly Coupled SSR + HTML Fragments**
   - Every user-facing page (`/collections`, `/items`, `/wishlists`, `/albums`, `/tags`, `/loans`, `/inventories`, `/admin`, `/user/{username}/...`, etc.) is rendered server-side by **Symfony 8.2 controllers** returning full HTML via **Twig**.
   - Client-side interactivity is handled by **Hotwire Stimulus (`@hotwired/stimulus`)** controllers in `assets/controllers/` (~60 small JS controllers) styled with **Materialize CSS** and bundled by **Vite**.
   - **Zero** Stimulus controllers call the `/api/*` REST endpoints. Every `fetch()` call in `assets/controllers/` hits dedicated Symfony web controller routes (e.g., `/datum/{type}`, `/datum/load-common-fields/{id}`, `/advanced-item-search/load-type-inputs/{type}`, `/items/autocomplete/{search}`, `/inventories/{id}/check`, `/wishlists/{id}/sort-wishes`, `/scrapers/*/scrap`), which return either **server-rendered HTML fragments** (often wrapped in JSON like `{"html": "..."}`) or small ad-hoc JSON payloads.
   - Authentication uses Symfony **session cookies + Remember Me cookies**, CSRF tokens, and `Sec-Fetch-Site` checks.

2. **External REST / JSON-LD API (`/api/*` via API Platform 5.0 + Lexik JWT) — Parallel Surface**
   - Mounted at `/api` (`config/routes/api_platform.yaml`) using `#[ApiResource]` attributes directly on Doctrine entities.
   - Authenticates via **JWT** (`POST /api/authentication_token` → `Authorization: Bearer <token>`).
   - Supports `application/ld+json`, `application/json`, and `text/html` (Swagger/OpenAPI docs at `/api/docs`), plus `multipart/form-data` for file/image uploads.
   - **Incomplete parity with the web UI**: Only 16 of the 26 entities are exposed via API Platform. Major features such as **Scrapers**, **Async Imports**, **Advanced Saved Searches**, **Statistics**, **Exports**, and **Admin Configuration/Errors** are **web-only** and have no `/api/*` endpoints.

> [!IMPORTANT]
> **Implication for a Rust Drop-In Replacement**  
> To be a true drop-in replacement for existing Koillection deployments, a Rust implementation must preserve:
> 1. **Database schema** (`koi_*` tables, UUID v4 string PKs, JSON column formats) and **`/uploads/{user_id}/...` file layout**.
> 2. **The `/api/*` REST/JSON-LD + JWT contract** and **`/api/metrics`** (for third-party clients, mobile apps, and Prometheus scrapers).
> 3. **Either** server-rendered HTML on the existing web routes (e.g., via Askama/Tera/Maud + the existing Stimulus/CSS assets or rewritten templates) **or** a new decoupled SPA frontend if you choose to intentionally break HTML route parity while keeping DB/API/env compatibility.

---

## 2. System Architecture & Runtime Topology

### Technology Stack (Current)
| Layer | Technology |
| :--- | :--- |
| **Runtime & Web Server** | PHP 8.6 on **FrankenPHP** (Caddy-based worker mode: 4 threads, 2 workers) |
| **Backend Framework** | Symfony 8.2, Doctrine ORM 3.8 / DBAL 4.6 |
| **API Layer** | API Platform 5.0, Lexik JWT Authentication Bundle 3.2, Nelmio CORS |
| **Frontend** | Twig 3.31, Stimulus 3.2, Materialize CSS 2.4, ECharts 6.1, Croppie, SortableJS, Vite 8.4 |
| **Database** | PostgreSQL (`>=10`, dev uses 18), MySQL (`>=8.0`), or MariaDB (`>=10.0`) |
| **Async & Scheduling** | Symfony Messenger (`doctrine_messenger_message` table) + Symfony Scheduler, supervised by `supervisord` |
| **Scraping** | Headless Chromium via `chrome-php/chrome` (CDP) + Symfony `NoPrivateNetworkHttpClient` + `DomCrawler` (XPath) + `JmesPath` |
| **Media & Archives** | PHP `ext-gd` (cropping & thumbnailing to JPEG/PNG/WebP/AVIF), `maennchen/zipstream-php` |

### Runtime Process Architecture
```mermaid
flowchart TD
    Client["Browser / Mobile App / Prometheus"] --> Caddy["FrankenPHP / Caddy (:80 / :443)"]
    Caddy -- "/uploads/* (CSP sandboxed)" --> Uploads[("Volume: /uploads")]
    Caddy -- "Web Routes (Session/Cookie)" --> WebCtrl["Symfony MVC Controllers + Twig"]
    Caddy -- "/api/* (JWT)" --> ApiCtrl["API Platform + MetricsController"]
    
    WebCtrl --> Services["Domain Services (Search, Scraper, Import, Cache, Graph)"]
    ApiCtrl --> Services
    Services --> ORM["Doctrine ORM + OwnershipFilter + VisibilityFilter"]
    ORM --> DB[("PostgreSQL / MySQL / MariaDB")]
    Services --> Uploads
    Services -- "HTML Scraping (CDP)" --> Chrome["Headless Chromium"]
    
    WebCtrl -- "ProcessImportMessage" --> Queue[("DB Table: doctrine_messenger_message")]
    Worker["Supervisord: messenger-import"] --> Queue
    Worker --> DB
    Worker --> Uploads
    Scheduler["Supervisord: messenger-scheduler (1h)"] -- "RemoveExpiredTemporaryFiles" --> TempFiles[("Temporary Import Files")]
```

### Container & Deployment Contract
- **Entrypoint** ([entrypoint.sh](file:///Users/mariuszrozycki/Workspace/koillection/docker/entrypoint.sh)): Validates mandatory env vars (`APP_SECRET`, `JWT_PASSPHRASE`, `DB_DRIVER`, `DB_NAME`, `DB_HOST`, `DB_PORT`, `DB_USER`, `DB_PASSWORD`, `DB_VERSION`), links `/uploads` to `public/uploads`, runs DB migrations, refreshes cached values, generates JWT RSA keypair if missing, and starts `supervisord` with 3 processes: `frankenphp`, `messenger-import`, and `messenger-scheduler`.
- **Healthcheck** ([Dockerfile](file:///Users/mariuszrozycki/Workspace/koillection/Dockerfile#L89)): `curl --fail http://localhost:$PORT/`
- **Security Headers** ([Caddyfile](file:///Users/mariuszrozycki/Workspace/koillection/docker/Caddyfile)): `X-Frame-Options: Deny`, `X-Content-Type-Options: nosniff`, `Referrer-Policy: same-origin`, `HSTS`, and `Content-Security-Policy: default-src 'none'; sandbox` specifically on `/uploads/*`.

---

## 3. Security, Multi-Tenancy & Visibility Architecture

### Authentication & Firewalls ([security.yaml](file:///Users/mariuszrozycki/Workspace/koillection/config/packages/security.yaml))
- **Roles**: `ROLE_USER` and `ROLE_ADMIN` (inherits `ROLE_USER`).
- **`main` firewall (`^/`)**: Form login via `UsernameOrEmailPasswordAuthenticator` (accepts username OR email), Symfony `auto` password hashing (bcrypt/argon2id), session cookie + 1-month `remember_me` cookie, logout at `/logout`.
  - **First-connection bootstrap**: If `koi_user` has 0 rows, `/` redirects to `/first-connection` to create the initial `ROLE_ADMIN` account.
  - **CSRF & Origin Guard**: Symfony CSRF tokens + [CrossSiteRequestListener.php](file:///Users/mariuszrozycki/Workspace/koillection/src/EventListener/CrossSiteRequestListener.php) rejecting non-safe requests outside `/api` when `Sec-Fetch-Site` is not `same-origin` or `none`.
- **`api` firewall (`^/api`)**: Stateless JWT authentication via `POST /api/authentication_token` (`{"username": "...", "password": "..."}`). Public endpoints: `/api`, `/api/docs`, `/api/authentication_token`, `/api/metrics` (gated by `enable-metrics` config flag).

### Request Contexts & Automatic Data Isolation
Every HTTP request passes through [ContextHandler.php](file:///Users/mariuszrozycki/Workspace/koillection/src/Service/ContextHandler.php) and [FilterListener.php](file:///Users/mariuszrozycki/Workspace/koillection/src/EventListener/FilterListener.php), which classify the request into one of three contexts:

| Context | URL Pattern | Context User | Active SQL Filters |
| :--- | :--- | :--- | :--- |
| **`default`** | Everything else (e.g., `/collections`, `/api/*`) | Logged-in user | `OwnershipFilter` (`owner_id = :user_id`) |
| **`shared`** | `/user/{username}/...` | User matching `{username}` | `OwnershipFilter` + `VisibilityFilter` |
| **`admin`** | `/admin/...` | Logged-in admin | None (full instance visibility) |

- **API Ownership**: In addition to `FilterListener`, [OwnershipExtension.php](file:///Users/mariuszrozycki/Workspace/koillection/src/Api/Doctrine/Extension/OwnershipExtension.php) enforces `owner = :current_user` on all API Platform collection and item queries.

### Three-Tier Cascading Visibility ([VisibilityEnum.php](file:///Users/mariuszrozycki/Workspace/koillection/src/Enum/VisibilityEnum.php))
Entities that can be shared (`Collection`, `Item`, `Datum`, `Wishlist`, `Wish`, `Album`, `Photo`) store three columns:
- `visibility`: User-chosen setting (`public`, `internal`, `private`).
- `parent_visibility`: Inherited visibility from the parent entity (e.g., parent collection, album, wishlist, or item).
- `final_visibility`: Effective visibility computed as the **most restrictive** of `visibility` and `parent_visibility`.
  - Anonymous visitors on `/user/{username}/...` see only `final_visibility = 'public'`.
  - Authenticated users visiting another user's `/user/{username}/...` see `final_visibility IN ('public', 'internal')`.
  - `private` is visible only to the owner in the `default` context.

### Two-Level Feature Toggles ([FeatureChecker.php](file:///Users/mariuszrozycki/Workspace/koillection/src/Service/FeatureChecker.php))
1. **Instance-level** (`koi_configuration`): `enable-scraping`, `enable-import`, `enable-metrics`.
2. **Per-user** (`koi_user` boolean columns): `wishlists`, `tags`, `signs`, `albums`, `loans`, `templates`, `history`, `statistics`, `scraping`, `import`.

---

## 4. Domain Data Model & Database Schema

All 26 entities live in `src/Entity/`, use `koi_`-prefixed tables, and use **36-character UUID strings (`CHAR(36)`)** as primary keys.

### Core Entity Relationship Diagram
```mermaid
erDiagram
    User ||--o{ Collection : owns
    User ||--o{ Wishlist : owns
    User ||--o{ Album : owns
    User ||--o{ Tag : owns
    User ||--o{ TagCategory : owns
    User ||--o{ Template : owns
    User ||--o{ ChoiceList : owns
    User ||--o{ Inventory : owns
    User ||--o{ Scraper : owns
    User ||--o{ Search : owns
    User ||--o{ Import : owns
    User ||--o{ Log : owns

    Collection ||--o{ Collection : "parent / children"
    Collection ||--o{ Item : contains
    Collection ||--o{ Datum : "has metadata"
    Collection }o--o| Template : "itemsDefaultTemplate"

    Item ||--o{ Datum : "has metadata"
    Item ||--o{ Loan : "lent via"
    Item }o--o{ Tag : "koi_item_tag"
    Item }o--o{ Item : "koi_item_related_item"

    Tag }o--o| TagCategory : categorized_by
    Template ||--o{ Field : defines
    Wishlist ||--o{ Wishlist : "parent / children"
    Wishlist ||--o{ Wish : contains
    Album ||--o{ Album : "parent / children"
    Album ||--o{ Photo : contains
    Scraper ||--o{ Path : "dataPaths"
    Search ||--o{ SearchBlock : blocks
    SearchBlock ||--o{ SearchFilter : filters
```

### Complete Table Inventory (26 Tables + 2 Join Tables + Messenger Queue)
| Table | Entity | Exposed on `/api`? | Key Responsibilities & Notable Columns |
| :--- | :--- | :---: | :--- |
| `koi_user` | `User` | Read-only (`GET`) | Auth credentials, roles, locale, timezone, currency, date format, theme, `disk_space_allowed` (default 512 MiB), 10 feature flags, 3 root `DisplayConfiguration` FKs |
| `koi_collection` | `Collection` | Full CRUD + image | Self-referencing tree (`parent_id`), `normalized_title`, `color`, cover `image`, `seen_counter`, `cached_values` (JSON), `items_default_template_id`, 2 `DisplayConfiguration` FKs, visibility fields |
| `koi_item` | `Item` | Full CRUD + image | `name`, `normalized_name`, `quantity`, `description`, `collection_id`, `image` + `_small`/`_large` thumbnails, `seen_counter`, `scraped_from_url`, visibility fields |
| `koi_datum` | `Datum` | Full CRUD + uploads | Custom typed field on `Item` or `Collection`; `type` (18 types), `label`, `value`, `normalized_value`, `position`, `currency`, `choice_list_id`, `image` (+ thumbnails), `file` (+ `original_filename`), `video`, visibility |
| `koi_tag` | `Tag` | Full CRUD + image | `label`, `normalized_label`, `description`, `image` (+ small thumb), `category_id`, `seen_counter`, `itemsDisplayConfiguration`, `visibility` |
| `koi_tag_category` | `TagCategory` | Full CRUD | `label`, `description`, hex `color` |
| `koi_template` | `Template` | Full CRUD | Reusable blueprint of custom fields (`name`) |
| `koi_field` | `Field` | Full CRUD | Ordered field definition in a `Template` (`name`, `position`, `type`, `visibility`, `choice_list_id`) |
| `koi_choice_list` | `ChoiceList` | Full CRUD | Reusable list of options (`name`, `choices` JSON array) for `choice-list` data |
| `koi_wishlist` | `Wishlist` | Full CRUD + image | Self-referencing tree, `normalized_name`, `color`, `image`, `seen_counter`, `cached_values` (JSON), `childrenDisplayConfiguration`, visibility |
| `koi_wish` | `Wish` | Full CRUD + image | `name`, `url`, `price`, `currency`, `comment`, `position` (sortable), `image` (+ small thumb), `scraped_from_url`, visibility |
| `koi_album` | `Album` | Full CRUD + image | Self-referencing tree, `normalized_title`, `color`, `image`, `seen_counter`, `cached_values` (JSON), 2 `DisplayConfiguration` FKs, visibility |
| `koi_photo` | `Photo` | Full CRUD + image | `title`, `comment`, `place`, `taken_at`, `image` (+ small thumb), visibility |
| `koi_loan` | `Loan` | Full CRUD | `item_id`, `lent_to`, `lent_at`, `returned_at` (null while active) |
| `koi_inventory` | `Inventory` | `GET`, `DELETE` | `name`, `content` (JSON snapshot of collection tree & checked item statuses) |
| `koi_display_configuration` | `DisplayConfiguration` | `GET`/`PUT`/`PATCH` | `display_mode` (`grid`/`list`), `sorting_property`, `sorting_type`, `sorting_direction`, visibility/counter toggles, `columns` (JSON) |
| `koi_log` | `Log` | Read-only (`GET`) | Audit trail of `create` / `delete` events (`type`, `logged_at`, `object_id`, `object_label`, `object_class`, `object_deleted`) |
| `koi_scraper` | `Scraper` | No | `name`, `type` (`item`/`collection`/`wish`), `content_type` (`html`/`json`), `url_pattern`, `name_path`, `image_path`, `price_path`, `headers` (JSON) |
| `koi_path` | `Path` | No | Child extraction rules of a `Scraper` (`name`, `type`, `path`, `position`) |
| `koi_search` | `Search` | No | Saved advanced item search (`name`, `number_of_results`, `display_configuration_id`) |
| `koi_search_block` | `SearchBlock` | No | Boolean group (`AND`/`OR`) within a `Search` |
| `koi_search_filter` | `SearchFilter` | No | Filter predicate (`condition`, `type`, `datum_label`, `datum_type`, `operator`, `value`) |
| `koi_import` | `Import` | No | Async import job tracker (`collection_id`, `filename`, `status`, `total_rows`, `processed_rows`, `imported_items`, `errors` JSON, `finished_at`) |
| `koi_configuration` | `Configuration` | No | Global instance key-value settings (`label` unique, `value`) |
| `koi_error` | `Error` | No | Deduplicated application error logs persisted by Monolog `DatabaseHandler` (`message`, `level`, `trace` JSON, `count`, `last_occurrence_at`) |
| `koi_item_tag` / `koi_item_related_item` | Join tables | — | Many-to-many join tables for item tags and related items |
| `doctrine_messenger_message` | Queue table | — | Symfony Messenger `import` and `failed` queues |

### Key Cross-Cutting Data Mechanics
1. **Materialized Tree Counters & Price Rollups (`cached_values` JSON)** ([CachedValuesCalculator.php](file:///Users/mariuszrozycki/Workspace/koillection/src/Service/CachedValuesCalculator.php)):
   - `Collection`, `Album`, and `Wishlist` store pre-computed subtree totals in `cached_values` to avoid expensive recursive SQL queries on page load.
   - Structure: `{"counters": {"publicCounters": {"children": N, "items": M}, "internalCounters": ..., "privateCounters": ...}, "prices": {"publicPrices": {"<label>": {"<currency>": float}}, ...}}`.
   - Updated via Doctrine event listeners (`RefreshCachedValuesListener`, `RefreshCachedValuesQueueListener`) and CLI command `app:refresh-cached-values`.
2. **Unicode Search Normalization** ([SearchNormalizer.php](file:///Users/mariuszrozycki/Workspace/koillection/src/Service/SearchNormalizer.php)):
   - Titles, names, tag labels, and datum values are mirrored into `normalized_*` columns using: Hiragana→Katakana transliteration → Unicode case-folding → NFD decomposition → stripping combining diacritical marks (`\p{Mn}`) → NFC recomposition.
3. **Media Storage & Thumbnails** ([ImageHandler.php](file:///Users/mariuszrozycki/Workspace/koillection/src/Service/ImageHandler.php)):
   - Stored under `public/uploads/{user_id}/{20-char-random}.{ext}` (allowlisted extensions, fallback `.bin`).
   - Avatars and collection/album/wishlist covers are cropped to `200×200`.
   - Item/Datum/Wish/Photo/Tag images generate `_small.{fmt}` (300px) and optionally `_large.{fmt}` (600px) thumbnails in the globally configured format (`keep original`, `jpeg`, `png`, `webp`, `avif`).

---

## 5. Features & Use-Cases

### 1. Collections & Items (Core Domain)
- **Hierarchical Collections**: Arbitrarily nested collections with custom cover image, accent color, visibility, custom metadata (`Datum`), and optional `itemsDefaultTemplate`.
- **Items**: Belong to a collection; support `quantity`, `description`, cover image, tags, bidirectional `relatedItems`, loans, and arbitrary ordered **custom fields (`Datum`)**.
- **18 Datum Types** ([DatumTypeEnum.php](file:///Users/mariuszrozycki/Workspace/koillection/src/Enum/DatumTypeEnum.php)):
  - *Text/Scalar*: `text`, `textarea`, `markdown` (CommonMark), `country`, `date`, `rating`, `number`, `price` (with currency, aggregated in `cached_values`), `link`, `list` (JSON array), `choice-list` (linked to `ChoiceList`), `checkbox`.
  - *Media/Files*: `image`, `sign` (signature image, surfaced in the dedicated Signatures gallery), `video`, `file` (arbitrary attachment with `original_filename`).
  - *Layout/Structure*: `section` (heading), `blank-line` (spacer).
- **Custom Display Configurations**: Every collection, album, wishlist, tag, saved search, and root index has a `DisplayConfiguration` controlling Grid vs. List view, sort property/direction (including sorting by custom `Datum` values), visible columns, and badge toggles.
- **Batch Operations**: Batch-tagging all items in a collection (`/collections/{id}/batch-tagging`), loading common fields from existing items in a collection (`/datum/load-common-fields/{id}`), or copying collection fields onto an item.

### 2. Templates & Choice Lists
- **Templates**: Reusable ordered sets of typed `Field` definitions that can be applied when creating/editing an item or set as a collection's default template.
- **Choice Lists**: Reusable dropdown/multi-select vocabularies referenced by `choice-list` fields and data.

### 3. Tags & Tag Categories
- Free-form tags with optional image, description, visibility, and color-coded `TagCategory`.
- Autocomplete (`/tags/autocomplete/{search}`), tag detail views showing tagged items, and one-click cleanup of unused tags (`/tags/delete-unused-tags`).

### 4. Wishlists & Wishes
- Nested wishlists with cover images, visibility, and counters.
- Wishes store name, URL, price + currency, comment, image, and drag-and-drop `position` (`/wishlists/{id}/sort-wishes`).
- **Transfer to Collection**: One-step workflow (`/wishes/{id}/transfer`) converts a wish into a real `Item` in a chosen collection.

### 5. Albums, Photos & Signatures
- **Albums & Photos**: Nested photo galleries (`title`, `comment`, `place`, `takenAt`, image + thumbnail) with lightbox viewing.
- **Signatures** (`/signatures`): Dedicated gallery aggregating all `Datum` records of type `sign` across the user's items.

### 6. Loans & Physical Inventories
- **Loans**: Track lending an item to a person (`lentTo`, `lentAt`, `returnedAt`), view active/returned loans (`/loans`), and mark items returned.
- **Inventories**: Snapshot selected collections into an interactive checklist (`koi_inventory.content` JSON) and check off physical items via AJAX (`/inventories/{id}/check`) to audit a physical collection.

### 7. Search & Advanced Saved Searches
- **Quick Search & Autocomplete** (`/search`, `/search/autocomplete/{term}`): Searches across collections, items, tags, albums, wishlists, and optionally custom `Datum` values using normalized strings.
- **Advanced Item Search** (`/advanced-item-search`): Visual query builder supporting nested `SearchBlock`s (`AND`/`OR`) and `SearchFilter`s on item name, collection, tag, or any custom `Datum` (supporting `=`, `!=`, `contains`, `not contains`, `>`, `>=`, `<`, `<=` with SQL `CAST` for numbers/ratings/dates, `exists`, `does not exist`, `empty`, `not empty`). Searches can be saved, re-run, and given custom `DisplayConfiguration`s.

### 8. Custom Web & JSON Scraping Engine
- Users define reusable **Scrapers** for `item`, `collection`, or `wish` entities.
- **HTML Mode**: Uses **XPath** templates wrapped in `#...#` placeholders (e.g., `#//h1/text()#`). Fetches pages via **Headless Chromium** (over CDP, waiting for DOM stability) with fallback to `CurlHttpClient`, or parses an uploaded HTML file. Strips `<script>`, `<template>`, and `<noscript>` before XPath evaluation.
- **JSON Mode**: Uses **JMESPath** templates wrapped in `#...#` placeholders against JSON APIs or uploaded JSON files.
- **Security**: [ScrapingUrlGuard.php](file:///Users/mariuszrozycki/Workspace/koillection/src/Service/Scraper/ScrapingUrlGuard.php) + `NoPrivateNetworkHttpClient` enforce `http`/`https` only and block private/loopback IP ranges (SSRF protection) on both direct HTTP requests and Chromium CDP `Fetch.requestPaused` intercepts.
- **Portability**: Scrapers can be exported as JSON and imported into another account/instance.

### 9. Async Bulk Imports & Exports
- **Imports** (`/collections/{id}/import`): Multi-step wizard — (1) upload CSV or ZIP archive (CSV + images), (2) map columns to item properties and typed `Datum` fields, (3) validate, detect duplicates, and preview rows/images, (4) select rows and dispatch `ProcessImportMessage` to the background Messenger worker. Progress and row errors are tracked in `koi_import` (`/imports`).
- **Exports** (`/tools`):
  - **Printable List** (`/tools/export/printable-list`): Print-friendly HTML view of all collections and items.
  - **CSV Export** (`/tools/export/csv`): Item ID, name, and collection title.
  - **Images ZIP Export** (`/tools/export/images`): Streaming ZIP of the user's `/uploads/{user_id}` directory (plus an admin-wide variant at `/admin/export/images`).

### 10. Statistics, History & Public Sharing
- **Statistics** (`/statistics`): ECharts visualizations built by `CalendarBuilder`, `ChartBuilder`, and `TreeBuilder` — item creation calendar heatmap, collection hierarchy tree, items evolution over time, and activity distributions by hour, weekday, day-of-month, and month.
- **History** (`/history`): Paginated, filterable timeline of `koi_log` (`create`/`delete` events).
- **Public/Internal Sharing** (`/user/{username}/...`): Read-only mirror of a user's collections, items, tags, wishlists, albums, signatures, statistics, and search, strictly filtered by `VisibilityFilter`.

### 11. User Preferences, Branding, i18n & Administration
- **Profile & Settings** (`/profile`, `/settings`): Avatar, email/password, timezone, locale (14+ languages with ICU translations dumped to JS), currency, date format, first day of week, theme (`light`/`dark`/`browser`), feature toggles, and search/grid preferences.
- **PWA**: Dynamic `/manifest.json` using configured app name and generated logo sizes (`16`–`512`px).
- **Admin Panel** (`/admin`): Dashboard (counters, disk usage, latest GitHub release check), User CRUD + per-user disk quota (`diskSpaceAllowed`), Global Configuration (app name, custom logo, thumbnail format, custom light/dark CSS, metrics/scraping/import toggles), Error Log viewer (`koi_error`), manual cache refresh (`/admin/refresh-caches`), and full image archive export.
- **Prometheus Metrics** (`/api/metrics`): Plain-text OpenMetrics/Prometheus counters per entity and disk usage (global + per-user labels) when `enable-metrics = 1`.
- **CLI Maintenance Commands** (`src/Command/`): `app:clean-up`, `app:refresh-cached-values`, `app:regenerate-thumbnails`, `app:regenerate-logs`, `app:translations:dump`, `app:migrate-from-mysql`.

---

## 6. Key Drop-In Replacement Considerations for Rust

When designing the Rust replacement, future agents should explicitly account for these compatibility boundaries:

1. **Database Compatibility**:
   - Preserve exact `koi_*` table names, `CHAR(36)` UUID PKs, JSON schemas (`cached_values`, `choices`, `columns`, `content`, `headers`, `roles`, `errors`), and support both **PostgreSQL** and **MySQL/MariaDB** (e.g., via `sqlx` or `sea-orm`).
   - Note that Symfony/Doctrine stores `password` using PHP `password_hash` (`$2y$` bcrypt or `$argon2id$`) — Rust's `bcrypt` and `argon2` crates can verify existing hashes seamlessly without forcing password resets.
2. **JWT & API Platform Compatibility (`/api/*`)**:
   - Existing API clients expect `POST /api/authentication_token` returning `{"token": "..."}`, RS256 JWTs signed with `JWT_SECRET_KEY`/`JWT_PUBLIC_KEY` (encrypted with `JWT_PASSPHRASE`), and API Platform's JSON-LD/Hydra (`@id`, `@type`, `hydra:member`, `hydra:totalItems`) or plain JSON payloads with IRI references (e.g., `"/api/collections/<uuid>"`).
3. **Frontend Strategy Decision**:
   - Because the current web UI is SSR Twig + Stimulus hitting HTML-returning endpoints, you have two clear paths:
     - **Path A (Full Web + API Drop-In)**: Render HTML server-side in Rust (e.g., Axum + Askama/MiniJinja) reusing the existing Vite/Stimulus/CSS frontend assets and matching all web + AJAX routes.
     - **Path B (Clean API + New SPA)**: Build a complete REST API in Rust covering *all* features (including scrapers, imports, advanced search, stats, admin), keep `/api/*` backward-compatible for existing clients, and pair it with a modern decoupled frontend (React/Svelte/Solid/Leptos).
4. **Search Normalization Parity**:
   - Replicate `SearchNormalizer` (Hiragana→Katakana + Unicode case-folding + NFD strip combining marks + NFC) using `unicode-normalization` + `icu` (`icu_casemap` / `icu_normalizer`) so existing `normalized_*` database values match queries identically.
5. **Single-Binary Advantage**:
   - Rust can replace FrankenPHP + Supervisord + Messenger workers + Scheduler with a **single async Tokio binary** (Axum HTTP server + in-process background import worker + `tokio::time` hourly cleanup task + native `image`/`zip` crates), dramatically reducing memory footprint. Pages that need JavaScript cannot be scraped by URL, because the Rust version does not run a headless browser.
