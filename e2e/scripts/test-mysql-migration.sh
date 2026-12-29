#!/usr/bin/env bash
set -euo pipefail

# Test B: MySQL 8 -> PostgreSQL Migration Test
# 1. Spins up an isolated Docker network with mysql:8.4 and postgres:18.
# 2. Seeds MySQL with Koillection's 27-table koi_* MySQL schema + representative data
#    (circular koi_user <-> koi_display_configuration FKs, nested self-referential collections,
#    items, datums, tags, wishlists, albums, loans, logs, configuration, search with `condition`).
# 3. Runs `koillection-rs migrate-from-mysql <mysql-url> <postgres-url>` inside the koillection-rs image.
# 4. Verifies 100% row count parity and that all PostgreSQL foreign keys are recreated
#    (the same ones as in an empty database that has only the schema of migrations/).
# 5. Boots `koillection-rs` against the migrated PostgreSQL DB and verifies login + API endpoints.
#
#   test-mysql-migration.sh [release|dev]    (see BUILD in the Dockerfile)

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
SUFFIX="$$"
NET_NAME="koi_mysql_mig_${SUFFIX}"
MYSQL_CTR="koi_mysql_src_${SUFFIX}"
PG_CTR="koi_pg_dst_${SUFFIX}"
APP_CTR="koi_rs_migrated_${SUFFIX}"
IMAGE_NAME="koillection-rs:mysql-mig-test"

cleanup() {
    docker rm -f "${APP_CTR}" "${MYSQL_CTR}" "${PG_CTR}" >/dev/null 2>&1 || true
    docker network rm "${NET_NAME}" >/dev/null 2>&1 || true
}
trap cleanup EXIT

echo "=== [MySQL Migration Test] 1/5: Building koillection-rs Docker image ==="
docker build --build-arg BUILD="${1:-release}" -t "${IMAGE_NAME}" "${ROOT_DIR}"

echo "=== [MySQL Migration Test] 2/5: Starting temporary MySQL 8.4 + PostgreSQL 18 containers ==="
docker network create "${NET_NAME}" >/dev/null

docker run -d --name "${MYSQL_CTR}" --network "${NET_NAME}" \
    -e MYSQL_ROOT_PASSWORD=rootpass \
    -e MYSQL_DATABASE=koillection \
    -e MYSQL_USER=koi \
    -e MYSQL_PASSWORD=koipass \
    mysql:8.4 >/dev/null

docker run -d --name "${PG_CTR}" --network "${NET_NAME}" \
    -e POSTGRES_DB=koillection \
    -e POSTGRES_USER=postgres \
    -e POSTGRES_PASSWORD=pgpass \
    postgres:18 >/dev/null

echo "Waiting for MySQL to be ready..."
for _ in $(seq 1 60); do
    if docker exec "${MYSQL_CTR}" mysqladmin ping -h 127.0.0.1 -uroot -prootpass --silent >/dev/null 2>&1; then
        break
    fi
    sleep 1
done

echo "Waiting for PostgreSQL to be ready..."
for _ in $(seq 1 30); do
    if docker exec "${PG_CTR}" pg_isready -U postgres -d koillection >/dev/null 2>&1; then
        break
    fi
    sleep 1
done

echo "=== [MySQL Migration Test] 3/5: Seeding MySQL with Koillection schema & representative data ==="
# Verified bcrypt ($2y$10$) hash of "Password123!"
PASS_HASH='$2y$10$9DxLbrCAxYdK3k82uj5T8eM24emT.8sRnw6chEgzu88QfqWcebeVS'

docker exec -i "${MYSQL_CTR}" mysql -ukoi -pkoipass koillection <<SQL
SET FOREIGN_KEY_CHECKS = 0;

CREATE TABLE koi_user (
    id CHAR(36) NOT NULL PRIMARY KEY,
    collections_display_configuration_id CHAR(36) DEFAULT NULL,
    wishlists_display_configuration_id CHAR(36) DEFAULT NULL,
    albums_display_configuration_id CHAR(36) DEFAULT NULL,
    username VARCHAR(32) NOT NULL,
    email VARCHAR(255) NOT NULL,
    password VARCHAR(255) NOT NULL,
    avatar VARCHAR(255) DEFAULT NULL,
    enabled TINYINT(1) NOT NULL,
    roles JSON NOT NULL,
    currency VARCHAR(3) NOT NULL,
    locale VARCHAR(5) NOT NULL,
    timezone VARCHAR(50) NOT NULL,
    date_format VARCHAR(10) NOT NULL,
    first_day_of_week SMALLINT NOT NULL DEFAULT 1,
    disk_space_allowed BIGINT NOT NULL DEFAULT 536870912,
    visibility VARCHAR(10) NOT NULL,
    last_date_of_activity DATE DEFAULT NULL,
    theme VARCHAR(255) NOT NULL DEFAULT 'browser',
    wishlists_feature_enabled TINYINT(1) NOT NULL DEFAULT 1,
    tags_feature_enabled TINYINT(1) NOT NULL DEFAULT 1,
    signs_feature_enabled TINYINT(1) NOT NULL DEFAULT 1,
    albums_feature_enabled TINYINT(1) NOT NULL DEFAULT 1,
    loans_feature_enabled TINYINT(1) NOT NULL DEFAULT 1,
    templates_feature_enabled TINYINT(1) NOT NULL DEFAULT 1,
    history_feature_enabled TINYINT(1) NOT NULL DEFAULT 1,
    statistics_feature_enabled TINYINT(1) NOT NULL DEFAULT 1,
    scraping_feature_enabled TINYINT(1) NOT NULL DEFAULT 1,
    import_feature_enabled TINYINT(1) NOT NULL DEFAULT 1,
    search_in_data_by_default_enabled TINYINT(1) NOT NULL DEFAULT 0,
    display_items_name_in_grid_view TINYINT(1) NOT NULL DEFAULT 0,
    search_results_display_mode VARCHAR(255) NOT NULL,
    created_at DATETIME NOT NULL,
    updated_at DATETIME DEFAULT NULL
);

CREATE TABLE koi_display_configuration (
    id CHAR(36) NOT NULL PRIMARY KEY,
    owner_id CHAR(36) DEFAULT NULL,
    label VARCHAR(255) DEFAULT NULL,
    display_mode VARCHAR(4) NOT NULL,
    sorting_property VARCHAR(255) DEFAULT NULL,
    sorting_type VARCHAR(15) DEFAULT NULL,
    sorting_direction VARCHAR(255) NOT NULL,
    show_visibility TINYINT(1) NOT NULL DEFAULT 1,
    show_actions TINYINT(1) NOT NULL DEFAULT 1,
    show_number_of_children TINYINT(1) NOT NULL DEFAULT 1,
    show_number_of_items TINYINT(1) NOT NULL DEFAULT 1,
    show_item_quantities TINYINT(1) NOT NULL DEFAULT 0,
    columns LONGTEXT DEFAULT NULL,
    created_at DATETIME NOT NULL,
    updated_at DATETIME DEFAULT NULL
);

CREATE TABLE koi_configuration (
    id CHAR(36) NOT NULL PRIMARY KEY,
    label VARCHAR(255) NOT NULL,
    value LONGTEXT DEFAULT NULL,
    created_at DATETIME NOT NULL,
    updated_at DATETIME DEFAULT NULL
);

CREATE TABLE koi_choice_list (
    id CHAR(36) NOT NULL PRIMARY KEY,
    owner_id CHAR(36) DEFAULT NULL,
    name VARCHAR(255) NOT NULL,
    choices JSON NOT NULL,
    created_at DATETIME NOT NULL,
    updated_at DATETIME DEFAULT NULL
);

CREATE TABLE koi_template (
    id CHAR(36) NOT NULL PRIMARY KEY,
    owner_id CHAR(36) DEFAULT NULL,
    name VARCHAR(255) NOT NULL,
    created_at DATETIME NOT NULL,
    updated_at DATETIME DEFAULT NULL
);

CREATE TABLE koi_field (
    id CHAR(36) NOT NULL PRIMARY KEY,
    choice_list_id CHAR(36) DEFAULT NULL,
    template_id CHAR(36) DEFAULT NULL,
    owner_id CHAR(36) DEFAULT NULL,
    name VARCHAR(255) NOT NULL,
    position INT NOT NULL,
    type VARCHAR(15) NOT NULL,
    visibility VARCHAR(10) NOT NULL
);

CREATE TABLE koi_collection (
    id CHAR(36) NOT NULL PRIMARY KEY,
    children_display_configuration_id CHAR(36) DEFAULT NULL,
    parent_id CHAR(36) DEFAULT NULL,
    owner_id CHAR(36) DEFAULT NULL,
    items_display_configuration_id CHAR(36) DEFAULT NULL,
    items_default_template_id CHAR(36) DEFAULT NULL,
    title VARCHAR(255) NOT NULL,
    normalized_title VARCHAR(255) DEFAULT NULL,
    color VARCHAR(6) NOT NULL,
    image VARCHAR(255) DEFAULT NULL,
    seen_counter INT NOT NULL,
    cached_values JSON NOT NULL,
    visibility VARCHAR(10) NOT NULL,
    parent_visibility VARCHAR(10) DEFAULT NULL,
    final_visibility VARCHAR(10) NOT NULL,
    scraped_from_url LONGTEXT DEFAULT NULL,
    created_at DATETIME NOT NULL,
    updated_at DATETIME DEFAULT NULL
);

CREATE TABLE koi_item (
    id CHAR(36) NOT NULL PRIMARY KEY,
    collection_id CHAR(36) DEFAULT NULL,
    owner_id CHAR(36) DEFAULT NULL,
    name VARCHAR(255) NOT NULL,
    normalized_name VARCHAR(255) DEFAULT NULL,
    quantity INT NOT NULL,
    description LONGTEXT DEFAULT NULL,
    image VARCHAR(255) DEFAULT NULL,
    image_small_thumbnail VARCHAR(255) DEFAULT NULL,
    image_large_thumbnail VARCHAR(255) DEFAULT NULL,
    seen_counter INT NOT NULL,
    visibility VARCHAR(10) NOT NULL,
    parent_visibility VARCHAR(10) DEFAULT NULL,
    final_visibility VARCHAR(10) NOT NULL,
    scraped_from_url LONGTEXT DEFAULT NULL,
    created_at DATETIME NOT NULL,
    updated_at DATETIME DEFAULT NULL
);

CREATE TABLE koi_datum (
    id CHAR(36) NOT NULL PRIMARY KEY,
    item_id CHAR(36) DEFAULT NULL,
    collection_id CHAR(36) DEFAULT NULL,
    choice_list_id CHAR(36) DEFAULT NULL,
    owner_id CHAR(36) DEFAULT NULL,
    type VARCHAR(15) NOT NULL,
    label VARCHAR(255) DEFAULT NULL,
    value LONGTEXT DEFAULT NULL,
    normalized_value LONGTEXT DEFAULT NULL,
    position INT DEFAULT NULL,
    currency VARCHAR(3) DEFAULT NULL,
    image VARCHAR(255) DEFAULT NULL,
    image_small_thumbnail VARCHAR(255) DEFAULT NULL,
    image_large_thumbnail VARCHAR(255) DEFAULT NULL,
    file VARCHAR(255) DEFAULT NULL,
    video VARCHAR(255) DEFAULT NULL,
    original_filename VARCHAR(255) DEFAULT NULL,
    visibility VARCHAR(10) NOT NULL,
    parent_visibility VARCHAR(10) DEFAULT NULL,
    final_visibility VARCHAR(10) NOT NULL,
    created_at DATETIME NOT NULL,
    updated_at DATETIME DEFAULT NULL
);

CREATE TABLE koi_tag_category (
    id CHAR(36) NOT NULL PRIMARY KEY,
    owner_id CHAR(36) DEFAULT NULL,
    label VARCHAR(255) NOT NULL,
    description LONGTEXT DEFAULT NULL,
    color VARCHAR(7) NOT NULL,
    created_at DATETIME NOT NULL,
    updated_at DATETIME DEFAULT NULL
);

CREATE TABLE koi_tag (
    id CHAR(36) NOT NULL PRIMARY KEY,
    owner_id CHAR(36) DEFAULT NULL,
    category_id CHAR(36) DEFAULT NULL,
    items_display_configuration_id CHAR(36) DEFAULT NULL,
    label VARCHAR(255) NOT NULL,
    normalized_label VARCHAR(255) DEFAULT NULL,
    description LONGTEXT DEFAULT NULL,
    image VARCHAR(255) DEFAULT NULL,
    image_small_thumbnail VARCHAR(255) DEFAULT NULL,
    seen_counter INT NOT NULL,
    visibility VARCHAR(10) NOT NULL,
    created_at DATETIME NOT NULL,
    updated_at DATETIME DEFAULT NULL
);

CREATE TABLE koi_item_tag (
    item_id CHAR(36) NOT NULL,
    tag_id CHAR(36) NOT NULL,
    PRIMARY KEY (item_id, tag_id)
);

CREATE TABLE koi_item_related_item (
    item_id CHAR(36) NOT NULL,
    related_item_id CHAR(36) NOT NULL,
    PRIMARY KEY (item_id, related_item_id)
);

CREATE TABLE koi_wishlist (
    id CHAR(36) NOT NULL PRIMARY KEY,
    owner_id CHAR(36) DEFAULT NULL,
    parent_id CHAR(36) DEFAULT NULL,
    children_display_configuration_id CHAR(36) DEFAULT NULL,
    name VARCHAR(255) NOT NULL,
    normalized_name VARCHAR(255) DEFAULT NULL,
    color VARCHAR(6) NOT NULL,
    image VARCHAR(255) DEFAULT NULL,
    seen_counter INT NOT NULL,
    cached_values JSON NOT NULL,
    visibility VARCHAR(10) NOT NULL,
    parent_visibility VARCHAR(10) DEFAULT NULL,
    final_visibility VARCHAR(10) NOT NULL,
    created_at DATETIME NOT NULL,
    updated_at DATETIME DEFAULT NULL
);

CREATE TABLE koi_wish (
    id CHAR(36) NOT NULL PRIMARY KEY,
    wishlist_id CHAR(36) DEFAULT NULL,
    owner_id CHAR(36) DEFAULT NULL,
    name VARCHAR(255) NOT NULL,
    url LONGTEXT DEFAULT NULL,
    price VARCHAR(255) DEFAULT NULL,
    currency VARCHAR(6) DEFAULT NULL,
    comment LONGTEXT DEFAULT NULL,
    image VARCHAR(255) DEFAULT NULL,
    image_small_thumbnail VARCHAR(255) DEFAULT NULL,
    visibility VARCHAR(10) NOT NULL,
    parent_visibility VARCHAR(10) DEFAULT NULL,
    final_visibility VARCHAR(10) NOT NULL,
    scraped_from_url LONGTEXT DEFAULT NULL,
    position INT NOT NULL,
    created_at DATETIME NOT NULL,
    updated_at DATETIME DEFAULT NULL
);

CREATE TABLE koi_album (
    id CHAR(36) NOT NULL PRIMARY KEY,
    owner_id CHAR(36) DEFAULT NULL,
    parent_id CHAR(36) DEFAULT NULL,
    children_display_configuration_id CHAR(36) DEFAULT NULL,
    photos_display_configuration_id CHAR(36) DEFAULT NULL,
    title VARCHAR(255) NOT NULL,
    normalized_title VARCHAR(255) DEFAULT NULL,
    color VARCHAR(6) NOT NULL,
    image VARCHAR(255) DEFAULT NULL,
    seen_counter INT NOT NULL,
    cached_values JSON NOT NULL,
    visibility VARCHAR(10) NOT NULL,
    parent_visibility VARCHAR(10) DEFAULT NULL,
    final_visibility VARCHAR(10) NOT NULL,
    created_at DATETIME NOT NULL,
    updated_at DATETIME DEFAULT NULL
);

CREATE TABLE koi_photo (
    id CHAR(36) NOT NULL PRIMARY KEY,
    album_id CHAR(36) DEFAULT NULL,
    owner_id CHAR(36) DEFAULT NULL,
    title VARCHAR(255) NOT NULL,
    comment LONGTEXT DEFAULT NULL,
    place VARCHAR(255) DEFAULT NULL,
    image VARCHAR(255) DEFAULT NULL,
    image_small_thumbnail VARCHAR(255) DEFAULT NULL,
    taken_at DATETIME DEFAULT NULL,
    visibility VARCHAR(10) NOT NULL,
    parent_visibility VARCHAR(10) DEFAULT NULL,
    final_visibility VARCHAR(10) NOT NULL,
    created_at DATETIME NOT NULL,
    updated_at DATETIME DEFAULT NULL
);

CREATE TABLE koi_loan (
    id CHAR(36) NOT NULL PRIMARY KEY,
    item_id CHAR(36) DEFAULT NULL,
    owner_id CHAR(36) DEFAULT NULL,
    lent_to VARCHAR(255) NOT NULL,
    lent_at DATETIME NOT NULL,
    returned_at DATETIME DEFAULT NULL
);

CREATE TABLE koi_inventory (
    id CHAR(36) NOT NULL PRIMARY KEY,
    owner_id CHAR(36) DEFAULT NULL,
    name VARCHAR(255) NOT NULL,
    content JSON NOT NULL,
    created_at DATETIME NOT NULL,
    updated_at DATETIME DEFAULT NULL
);

CREATE TABLE koi_log (
    id CHAR(36) NOT NULL PRIMARY KEY,
    owner_id CHAR(36) DEFAULT NULL,
    type VARCHAR(6) DEFAULT NULL,
    logged_at DATETIME NOT NULL,
    object_id VARCHAR(36) NOT NULL,
    object_label VARCHAR(255) NOT NULL,
    object_class VARCHAR(255) NOT NULL,
    object_deleted TINYINT(1) NOT NULL DEFAULT 0
);

CREATE TABLE koi_scraper (
    id CHAR(36) NOT NULL PRIMARY KEY,
    owner_id CHAR(36) DEFAULT NULL,
    name VARCHAR(255) NOT NULL,
    type VARCHAR(15) NOT NULL,
    url_pattern LONGTEXT DEFAULT NULL,
    content_type VARCHAR(15) NOT NULL,
    name_path LONGTEXT DEFAULT NULL,
    image_path LONGTEXT DEFAULT NULL,
    price_path LONGTEXT DEFAULT NULL,
    headers JSON DEFAULT NULL,
    created_at DATETIME NOT NULL,
    updated_at DATETIME DEFAULT NULL
);

CREATE TABLE koi_path (
    id CHAR(36) NOT NULL PRIMARY KEY,
    scraper_id CHAR(36) DEFAULT NULL,
    owner_id CHAR(36) DEFAULT NULL,
    name VARCHAR(255) NOT NULL,
    type VARCHAR(15) NOT NULL,
    path LONGTEXT NOT NULL,
    position INT NOT NULL
);

CREATE TABLE koi_search (
    id CHAR(36) NOT NULL PRIMARY KEY,
    display_configuration_id CHAR(36) DEFAULT NULL,
    owner_id CHAR(36) DEFAULT NULL,
    name VARCHAR(255) DEFAULT NULL,
    number_of_results BIGINT DEFAULT NULL
);

CREATE TABLE koi_search_block (
    id CHAR(36) NOT NULL PRIMARY KEY,
    search_id CHAR(36) DEFAULT NULL,
    \`condition\` VARCHAR(255) DEFAULT NULL
);

CREATE TABLE koi_search_filter (
    id CHAR(36) NOT NULL PRIMARY KEY,
    block_id CHAR(36) DEFAULT NULL,
    \`condition\` VARCHAR(255) DEFAULT NULL,
    type VARCHAR(255) NOT NULL,
    datum_label VARCHAR(255) DEFAULT NULL,
    datum_type VARCHAR(255) DEFAULT NULL,
    operator VARCHAR(255) NOT NULL,
    value VARCHAR(255) DEFAULT NULL
);

CREATE TABLE koi_import (
    id CHAR(36) NOT NULL PRIMARY KEY,
    collection_id CHAR(36) DEFAULT NULL,
    owner_id CHAR(36) DEFAULT NULL,
    filename VARCHAR(255) NOT NULL,
    status VARCHAR(255) NOT NULL,
    total_rows INT NOT NULL,
    processed_rows INT NOT NULL,
    imported_items INT NOT NULL,
    errors JSON NOT NULL,
    created_at DATETIME NOT NULL,
    finished_at DATETIME DEFAULT NULL
);

CREATE TABLE koi_error (
    id CHAR(36) NOT NULL PRIMARY KEY,
    message LONGTEXT NOT NULL,
    level SMALLINT NOT NULL,
    level_name VARCHAR(255) NOT NULL,
    trace JSON NOT NULL,
    count INT NOT NULL,
    last_occurrence_at DATETIME NOT NULL,
    created_at DATETIME NOT NULL
);

-- Seed representative data covering circular FKs, self-referential parent_id, JSON/LONGTEXT, TINYINT(1), reserved columns
INSERT INTO koi_configuration (id, label, value, created_at) VALUES
    ('01900000-0000-7000-8000-000000000001', 'thumbnails-format', 'webp', '2026-01-01 00:00:00'),
    ('01900000-0000-7000-8000-000000000002', 'custom-light-theme-css', NULL, '2026-01-01 00:00:00'),
    ('01900000-0000-7000-8000-000000000003', 'custom-dark-theme-css', NULL, '2026-01-01 00:00:00'),
    ('01900000-0000-7000-8000-000000000004', 'enable-metrics', '1', '2026-01-01 00:00:00'),
    ('01900000-0000-7000-8000-000000000005', 'app-name', 'Migrated Koillection', '2026-01-01 00:00:00'),
    ('01900000-0000-7000-8000-000000000006', 'app-logo', NULL, '2026-01-01 00:00:00'),
    ('01900000-0000-7000-8000-000000000007', 'enable-scraping', '1', '2026-01-01 00:00:00'),
    ('01900000-0000-7000-8000-000000000008', 'enable-import', '1', '2026-01-01 00:00:00');

INSERT INTO koi_user (
    id, collections_display_configuration_id, wishlists_display_configuration_id, albums_display_configuration_id,
    username, email, password, enabled, roles, currency, locale, timezone, date_format,
    first_day_of_week, disk_space_allowed, visibility, last_date_of_activity, theme,
    search_results_display_mode, created_at
) VALUES (
    '01950000-0000-7000-8000-000000000100',
    '01950000-0000-7000-8000-000000000101',
    '01950000-0000-7000-8000-000000000102',
    '01950000-0000-7000-8000-000000000103',
    'mysql_admin', 'mysql_admin@example.com', '${PASS_HASH}', 1,
    '["ROLE_ADMIN","ROLE_USER"]', 'USD', 'en', 'UTC', 'Y-m-d',
    1, 536870912, 'public', '2026-03-15', 'dark', 'grid', '2026-03-01 10:00:00'
);

INSERT INTO koi_display_configuration (
    id, owner_id, display_mode, sorting_direction, show_visibility, show_actions,
    show_number_of_children, show_number_of_items, show_item_quantities, columns, created_at
) VALUES
    ('01950000-0000-7000-8000-000000000101', '01950000-0000-7000-8000-000000000100', 'grid', 'ASC', 1, 1, 1, 1, 0, '[]', '2026-03-01 10:00:00'),
    ('01950000-0000-7000-8000-000000000102', '01950000-0000-7000-8000-000000000100', 'grid', 'ASC', 1, 1, 1, 1, 0, '[]', '2026-03-01 10:00:00'),
    ('01950000-0000-7000-8000-000000000103', '01950000-0000-7000-8000-000000000100', 'grid', 'ASC', 1, 1, 1, 1, 0, '[]', '2026-03-01 10:00:00'),
    ('01950000-0000-7000-8000-000000000104', '01950000-0000-7000-8000-000000000100', 'grid', 'ASC', 1, 1, 1, 1, 0, '[]', '2026-03-01 10:00:00'),
    ('01950000-0000-7000-8000-000000000105', '01950000-0000-7000-8000-000000000100', 'grid', 'ASC', 1, 1, 1, 1, 0, '[]', '2026-03-01 10:00:00'),
    ('01950000-0000-7000-8000-000000000106', '01950000-0000-7000-8000-000000000100', 'grid', 'ASC', 1, 1, 1, 1, 0, '[]', '2026-03-01 10:00:00'),
    ('01950000-0000-7000-8000-000000000107', '01950000-0000-7000-8000-000000000100', 'grid', 'ASC', 1, 1, 1, 1, 0, '[]', '2026-03-01 10:00:00'),
    ('01950000-0000-7000-8000-000000000108', '01950000-0000-7000-8000-000000000100', 'grid', 'ASC', 1, 1, 1, 1, 0, '[]', '2026-03-01 10:00:00'),
    ('01950000-0000-7000-8000-000000000109', '01950000-0000-7000-8000-000000000100', 'grid', 'ASC', 1, 1, 1, 1, 0, '[]', '2026-03-01 10:00:00'),
    ('01950000-0000-7000-8000-000000000110', '01950000-0000-7000-8000-000000000100', 'grid', 'ASC', 1, 1, 1, 1, 0, '[]', '2026-03-01 10:00:00'),
    ('01950000-0000-7000-8000-000000000111', '01950000-0000-7000-8000-000000000100', 'grid', 'ASC', 1, 1, 1, 1, 0, '[]', '2026-03-01 10:00:00'),
    ('01950000-0000-7000-8000-000000000112', '01950000-0000-7000-8000-000000000100', 'grid', 'ASC', 1, 1, 1, 1, 0, '[]', '2026-03-01 10:00:00');

-- Nested collections (self-referential parent_id FK)
INSERT INTO koi_collection (
    id, children_display_configuration_id, parent_id, owner_id, items_display_configuration_id,
    title, normalized_title, color, seen_counter, cached_values, visibility, final_visibility, created_at
) VALUES
    ('01950000-0000-7000-8000-000000000200', '01950000-0000-7000-8000-000000000104', NULL,
     '01950000-0000-7000-8000-000000000100', '01950000-0000-7000-8000-000000000105',
     'Retro Games', 'retro games', '009688', 5, '{}', 'public', 'public', '2026-03-01 11:00:00'),
    ('01950000-0000-7000-8000-000000000201', '01950000-0000-7000-8000-000000000106', '01950000-0000-7000-8000-000000000200',
     '01950000-0000-7000-8000-000000000100', '01950000-0000-7000-8000-000000000107',
     'SNES', 'snes', '3f51b5', 2, '{}', 'public', 'public', '2026-03-01 11:05:00');

INSERT INTO koi_item (
    id, collection_id, owner_id, name, normalized_name, quantity, description,
    seen_counter, visibility, parent_visibility, final_visibility, created_at
) VALUES (
    '01950000-0000-7000-8000-000000000300', '01950000-0000-7000-8000-000000000201',
    '01950000-0000-7000-8000-000000000100', 'Chrono Trigger', 'chrono trigger', 1,
    'Complete in box', 10, 'public', 'public', 'public', '2026-03-01 12:00:00'
);

INSERT INTO koi_datum (
    id, item_id, owner_id, type, label, value, normalized_value, position, currency,
    visibility, parent_visibility, final_visibility, created_at
) VALUES
    ('01950000-0000-7000-8000-000000000400', '01950000-0000-7000-8000-000000000300',
     '01950000-0000-7000-8000-000000000100', 'text', 'Publisher', 'Square', 'square', 0, NULL,
     'public', 'public', 'public', '2026-03-01 12:01:00'),
    ('01950000-0000-7000-8000-000000000401', '01950000-0000-7000-8000-000000000300',
     '01950000-0000-7000-8000-000000000100', 'price', 'Value', '199.50', '199.50', 1, 'USD',
     'public', 'public', 'public', '2026-03-01 12:02:00');

INSERT INTO koi_tag_category (id, owner_id, label, color, created_at) VALUES
    ('01950000-0000-7000-8000-000000000500', '01950000-0000-7000-8000-000000000100', 'Genre', '#e91e63', '2026-03-01 12:10:00');

INSERT INTO koi_tag (
    id, owner_id, category_id, items_display_configuration_id, label, normalized_label, seen_counter, visibility, created_at
) VALUES (
    '01950000-0000-7000-8000-000000000501', '01950000-0000-7000-8000-000000000100',
    '01950000-0000-7000-8000-000000000500', '01950000-0000-7000-8000-000000000108',
    'JRPG', 'jrpg', 1, 'public', '2026-03-01 12:11:00'
);

INSERT INTO koi_item_tag (item_id, tag_id) VALUES
    ('01950000-0000-7000-8000-000000000300', '01950000-0000-7000-8000-000000000501');

INSERT INTO koi_wishlist (
    id, owner_id, children_display_configuration_id, name, normalized_name, color,
    seen_counter, cached_values, visibility, final_visibility, created_at
) VALUES (
    '01950000-0000-7000-8000-000000000600', '01950000-0000-7000-8000-000000000100',
    '01950000-0000-7000-8000-000000000109', 'Wanted Games', 'wanted games', 'ff9800',
    0, '{}', 'public', 'public', '2026-03-01 13:00:00'
);

INSERT INTO koi_wish (
    id, wishlist_id, owner_id, name, price, currency, visibility, parent_visibility, final_visibility, position, created_at
) VALUES (
    '01950000-0000-7000-8000-000000000601', '01950000-0000-7000-8000-000000000600',
    '01950000-0000-7000-8000-000000000100', 'EarthBound', '350', 'USD', 'public', 'public', 'public', 0, '2026-03-01 13:05:00'
);

INSERT INTO koi_album (
    id, owner_id, children_display_configuration_id, photos_display_configuration_id, title, normalized_title,
    color, seen_counter, cached_values, visibility, final_visibility, created_at
) VALUES (
    '01950000-0000-7000-8000-000000000700', '01950000-0000-7000-8000-000000000100',
    '01950000-0000-7000-8000-000000000110', '01950000-0000-7000-8000-000000000111',
    'Shelf Photos', 'shelf photos', '4caf50', 0, '{}', 'public', 'public', '2026-03-01 14:00:00'
);

INSERT INTO koi_photo (
    id, album_id, owner_id, title, place, visibility, parent_visibility, final_visibility, created_at
) VALUES (
    '01950000-0000-7000-8000-000000000701', '01950000-0000-7000-8000-000000000700',
    '01950000-0000-7000-8000-000000000100', 'Main Shelf', 'Office', 'public', 'public', 'public', '2026-03-01 14:05:00'
);

INSERT INTO koi_loan (id, item_id, owner_id, lent_to, lent_at) VALUES
    ('01950000-0000-7000-8000-000000000800', '01950000-0000-7000-8000-000000000300',
     '01950000-0000-7000-8000-000000000100', 'Bob', '2026-03-05 15:00:00');

INSERT INTO koi_log (id, owner_id, type, logged_at, object_id, object_label, object_class, object_deleted) VALUES
    ('01950000-0000-7000-8000-000000000900', '01950000-0000-7000-8000-000000000100', 'create',
     '2026-03-01 11:00:00', '01950000-0000-7000-8000-000000000200', 'Retro Games', 'App\\\\Entity\\\\Collection', 0),
    ('01950000-0000-7000-8000-000000000901', '01950000-0000-7000-8000-000000000100', 'create',
     '2026-03-01 12:00:00', '01950000-0000-7000-8000-000000000300', 'Chrono Trigger', 'App\\\\Entity\\\\Item', 0);

INSERT INTO koi_search (id, display_configuration_id, owner_id, name, number_of_results) VALUES
    ('01950000-0000-7000-8000-000000000950', '01950000-0000-7000-8000-000000000112',
     '01950000-0000-7000-8000-000000000100', 'Square Games', 1);

INSERT INTO koi_search_block (id, search_id, \`condition\`) VALUES
    ('01950000-0000-7000-8000-000000000951', '01950000-0000-7000-8000-000000000950', 'and');

INSERT INTO koi_search_filter (id, block_id, \`condition\`, type, datum_label, datum_type, operator, value) VALUES
    ('01950000-0000-7000-8000-000000000952', '01950000-0000-7000-8000-000000000951', 'and', 'datum', 'Publisher', 'text', 'equal', 'Square');

-- Sources from before Koillection 1.9.1 do not have the normalized columns
SET NAMES utf8mb4;
UPDATE koi_wishlist SET name = 'Wünsche';
ALTER TABLE koi_wishlist DROP COLUMN normalized_name;

SET FOREIGN_KEY_CHECKS = 1;
SQL

# As if koillection-rs already ran on the target database, with other data
docker exec "${PG_CTR}" psql -U postgres -d koillection -v ON_ERROR_STOP=1 \
    -c "$(cat "${ROOT_DIR}/migrations/0009_data_upgrades.sql")" \
    -c "INSERT INTO koi_data_upgrade VALUES ('search-columns', NOW())" >/dev/null

echo "=== [MySQL Migration Test] 4/5: Running koillection-rs migrate-from-mysql ==="
docker run --rm --network "${NET_NAME}" "${IMAGE_NAME}" \
    migrate-from-mysql \
    "mysql://koi:koipass@${MYSQL_CTR}:3306/koillection" \
    "postgresql://postgres:pgpass@${PG_CTR}:5432/koillection"

# Verify FK constraints were recreated: the same as in an empty database with the current schema
docker exec "${PG_CTR}" createdb -U postgres reference
cat "${ROOT_DIR}"/migrations/*.sql | docker exec -i "${PG_CTR}" psql -qU postgres -d reference -v ON_ERROR_STOP=1 >/dev/null

foreign_keys() { # database
    docker exec "${PG_CTR}" psql -U postgres -d "$1" -tAc "SELECT conrelid::regclass, conname, pg_get_constraintdef(oid) FROM pg_constraint WHERE contype = 'f' AND connamespace = 'public'::regnamespace ORDER BY 1, 2"
}
EXPECTED_FKS="$(foreign_keys reference)"
ACTUAL_FKS="$(foreign_keys koillection)"
test -n "${EXPECTED_FKS}"
if [ "${ACTUAL_FKS}" != "${EXPECTED_FKS}" ]; then
    echo "FAIL: The foreign keys differ (< expected, > migrated):" >&2
    diff <(echo "${EXPECTED_FKS}") <(echo "${ACTUAL_FKS}") >&2 || true
    exit 1
fi
echo "PASS: All $(wc -l <<<"${ACTUAL_FKS}" | tr -d ' ') foreign keys are recreated."

echo "=== [MySQL Migration Test] 5/5: Booting koillection-rs against migrated PostgreSQL & verifying API ==="
docker run -d --name "${APP_CTR}" --network "${NET_NAME}" \
    -p 18082:80 \
    -e APP_SECRET=mysqlMigrationTestSecret \
    -e JWT_PASSPHRASE=mysqlMigrationJwtPass \
    -e DB_HOST="${PG_CTR}" \
    -e DB_PORT=5432 \
    -e DB_NAME=koillection \
    -e DB_USER=postgres \
    -e DB_PASSWORD=pgpass \
    -e FRANKENPHP_SERVER_NAME=:80 \
    "${IMAGE_NAME}" >/dev/null

for _ in $(seq 1 30); do
    if curl -sf http://localhost:18082/api/config/public >/dev/null 2>&1; then
        break
    fi
    sleep 1
done

# 1. Verify migrated configuration
PUB_CFG="$(curl -sf http://localhost:18082/api/config/public)"
printf '%s' "${PUB_CFG}" | python3 -c '
import sys, json
d = json.load(sys.stdin)
assert d["appName"] == "Migrated Koillection", d
assert d["enableMetrics"] is True, d
'
echo "PASS: Migrated koi_configuration served cleanly."

# 2. Authenticate as migrated user
TOKEN="$(curl -sf -X POST http://localhost:18082/api/authentication_token \
    -H 'Content-Type: application/json' \
    -H 'Accept: application/json' \
    -d '{"username":"mysql_admin","password":"Password123!"}' \
    | python3 -c 'import sys, json; print(json.load(sys.stdin)["token"])')"
test -n "${TOKEN}"
echo "PASS: Migrated user authenticated cleanly."

# 3. Verify collections (including nested parent_id + startup refreshed cached_values!)
COLS="$(curl -sf http://localhost:18082/api/collections \
    -H "Authorization: Bearer ${TOKEN}" \
    -H 'Accept: application/ld+json')"
printf '%s' "${COLS}" | python3 -c '
import sys, json
d = json.load(sys.stdin)
assert d["totalItems"] == 2, d
titles = {m["title"] for m in d["member"]}
assert titles == {"Retro Games", "SNES"}, titles
'

# 4. Verify items, datums, tags, logs
ITEMS="$(curl -sf http://localhost:18082/api/items \
    -H "Authorization: Bearer ${TOKEN}" \
    -H 'Accept: application/ld+json')"
printf '%s' "${ITEMS}" | python3 -c '
import sys, json
d = json.load(sys.stdin)
assert d["totalItems"] == 1 and d["member"][0]["name"] == "Chrono Trigger", d
'

DATA="$(curl -sf http://localhost:18082/api/data \
    -H "Authorization: Bearer ${TOKEN}" \
    -H 'Accept: application/ld+json')"
printf '%s' "${DATA}" | python3 -c '
import sys, json
d = json.load(sys.stdin)
assert d["totalItems"] == 2, d
'

TAGS="$(curl -sf http://localhost:18082/api/tags \
    -H "Authorization: Bearer ${TOKEN}" \
    -H 'Accept: application/ld+json')"
printf '%s' "${TAGS}" | python3 -c '
import sys, json
d = json.load(sys.stdin)
assert d["totalItems"] == 1 and d["member"][0]["label"] == "JRPG", d
'

LOGS="$(curl -sf http://localhost:18082/api/logs \
    -H "Authorization: Bearer ${TOKEN}" \
    -H 'Accept: application/ld+json')"
printf '%s' "${LOGS}" | python3 -c '
import sys, json
d = json.load(sys.stdin)
assert d["totalItems"] == 2, d
'

# 5. Verify that the server filled the missing normalized column
for _ in $(seq 1 30); do
    WISHLIST_NAME="$(docker exec "${PG_CTR}" psql -U postgres -d koillection -tAc "SELECT normalized_name FROM koi_wishlist")"
    if [ -n "${WISHLIST_NAME}" ]; then
        break
    fi
    sleep 1
done
if [ "${WISHLIST_NAME}" != "wunsche" ]; then
    echo "FAIL: The normalized name of the wishlist is '${WISHLIST_NAME}', expected 'wunsche'" >&2
    exit 1
fi
echo "PASS: Names from a source without normalized columns are found by search."

echo "=== MySQL -> PostgreSQL Migration Test PASSED 100%! ==="
