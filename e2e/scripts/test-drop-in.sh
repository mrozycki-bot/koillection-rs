#!/usr/bin/env bash
set -euo pipefail

# Test A: Legacy PHP -> koillection-rs Drop-In Parity Test
# 1. Start Legacy PHP Koillection + fresh PostgreSQL + shared /uploads volume.
# 2. Create an admin user (using Legacy PHP's own password_hash), authenticate via Legacy PHP JWT,
#    create a collection with cover image, an item with image + custom datum, and verify logs.
# 3. Extract Legacy PHP's encrypted RSA JWT keypair (/app/public/config/jwt/{private,public}.pem).
# 4. Stop Legacy PHP container.
# 5. Boot koillection-rs Docker container against the EXACT same PostgreSQL DB, /uploads volume,
#    and Legacy PHP JWT keypair.
# 6. Verify koillection-rs authenticates the existing user with their existing PHP password hash
#    and Legacy PHP JWT keypair, serves all existing collections/items/images/data/logs, and
#    passes `koillection-rs clean-up --dry-run` with 0 orphaned files.
# 7. Restart koillection-rs and verify that interrupted imports and GitHub Pages exports, and only
#    those, are marked as failed, and that waiting and interrupted exports are started again.
#
#   test-drop-in.sh [release|dev]    (see BUILD in the Dockerfile)

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
COMPOSE_FILE="${ROOT_DIR}/e2e/docker-compose.e2e.yml"
COMPOSE=(docker compose -f "${COMPOSE_FILE}")
TMP_DIR="$(mktemp -d)"

cleanup() {
    rm -rf "${TMP_DIR}"
}
trap cleanup EXIT

echo "=== [Drop-In Test] 1/7: Starting fresh PostgreSQL + Legacy PHP Koillection ==="
"${COMPOSE[@]}" --profile legacy-php --profile rust-yew --profile runner down -v --remove-orphans
"${COMPOSE[@]}" --profile legacy-php up -d --build --wait

PHP_CID="$("${COMPOSE[@]}" ps -q koillection-legacy)"
PG_CID="$("${COMPOSE[@]}" ps -q postgresql)"

echo "=== [Drop-In Test] 2/7: Seeding admin user with live PHP password_hash & creating data via Legacy PHP API ==="
ADMIN_PASS="DropInPass123!"
PHP_HASH="$(docker exec "${PHP_CID}" php -r 'echo password_hash($argv[1], PASSWORD_BCRYPT);' -- "${ADMIN_PASS}")"
USER_ID="01950000-0000-7000-8000-000000000010"
COL_DC_ID="01950000-0000-7000-8000-000000000011"
WISH_DC_ID="01950000-0000-7000-8000-000000000012"
ALBUM_DC_ID="01950000-0000-7000-8000-000000000013"

docker exec -i "${PG_CID}" psql -v ON_ERROR_STOP=1 -U postgres -d koillection <<SQL
BEGIN;
INSERT INTO koi_user (
    id, username, email, password, enabled, roles, currency, locale, timezone,
    date_format, first_day_of_week, disk_space_allowed, visibility, theme,
    wishlists_feature_enabled, tags_feature_enabled, signs_feature_enabled,
    albums_feature_enabled, loans_feature_enabled, templates_feature_enabled,
    history_feature_enabled, statistics_feature_enabled, scraping_feature_enabled,
    import_feature_enabled, search_in_data_by_default_enabled,
    display_items_name_in_grid_view, search_results_display_mode, created_at
) VALUES (
    '${USER_ID}', 'dropin_admin', 'dropin@example.com', '${PHP_HASH}', true,
    '["ROLE_ADMIN","ROLE_USER"]', 'EUR', 'en', 'UTC', 'Y-m-d', 1, 536870912,
    'public', 'browser', true, true, true, true, true, true, true, true, true,
    true, false, false, 'grid', NOW()
);
INSERT INTO koi_display_configuration (
    id, owner_id, display_mode, sorting_direction, show_visibility, show_actions,
    show_number_of_children, show_number_of_items, show_item_quantities, columns, created_at
) VALUES
    ('${COL_DC_ID}', '${USER_ID}', 'grid', 'ASC', true, true, true, true, false, '[]', NOW()),
    ('${WISH_DC_ID}', '${USER_ID}', 'grid', 'ASC', true, true, true, true, false, '[]', NOW()),
    ('${ALBUM_DC_ID}', '${USER_ID}', 'grid', 'ASC', true, true, true, true, false, '[]', NOW());
UPDATE koi_user SET
    collections_display_configuration_id = '${COL_DC_ID}',
    wishlists_display_configuration_id = '${WISH_DC_ID}',
    albums_display_configuration_id = '${ALBUM_DC_ID}'
WHERE id = '${USER_ID}';
COMMIT;
SQL

# Users whose passwords are written as JSON strings, with hashes made by Legacy PHP's own hasher
SPECIAL_PASSWORDS=(
    '"Correct horse battery staple 1, correct horse battery staple 2, correct horse battery staple 3"'
    '"Zażółć gęślą jaźń 1"'
    '"żółćżółćżółćżółćżółćżółćżółćżółćżółćżółć1"'
    '"abc\u0000defgh1"'
)
# Reads "verify HASH JSON_PASSWORD" or "hash - JSON_PASSWORD" from the arguments
PHP_HASHER='require "/app/public/vendor/autoload.php";
    $hasher = (new Symfony\Component\PasswordHasher\Hasher\PasswordHasherFactory(
        ["user" => ["algorithm" => "auto"]]))->getPasswordHasher("user");
    $password = json_decode($argv[3], flags: JSON_THROW_ON_ERROR);
    echo $argv[1] === "hash" ? $hasher->hash($password)
        : ($hasher->verify($argv[2], $password) ? "valid" : "invalid");'
for i in "${!SPECIAL_PASSWORDS[@]}"; do
    SPECIAL_HASH="$(docker exec "${PHP_CID}" php -r "${PHP_HASHER}" -- hash - "${SPECIAL_PASSWORDS[$i]}")"
    docker exec -i "${PG_CID}" psql -v ON_ERROR_STOP=1 -U postgres -d koillection <<SQL
INSERT INTO koi_user
SELECT (jsonb_populate_record(u, jsonb_build_object(
    'id', '01950000-0000-7000-8000-00000000020${i}', 'username', 'special${i}',
    'email', 'special${i}@example.com', 'password', '${SPECIAL_HASH}', 'roles', '["ROLE_USER"]'::jsonb,
    'collections_display_configuration_id', NULL, 'wishlists_display_configuration_id', NULL,
    'albums_display_configuration_id', NULL))).*
FROM koi_user u WHERE u.id = '${USER_ID}';
SQL
done

# Authenticate against Legacy PHP
PHP_TOKEN="$(curl -sf -X POST http://localhost:8081/api/authentication_token \
    -H 'Content-Type: application/json' \
    -H 'Accept: application/json' \
    -d "{\"username\":\"dropin_admin\",\"password\":\"${ADMIN_PASS}\"}" \
    | python3 -c 'import sys, json; print(json.load(sys.stdin)["token"])')"

if [ -z "${PHP_TOKEN}" ]; then
    echo "ERROR: Failed to authenticate against Legacy PHP"
    exit 1
fi
echo "Legacy PHP JWT obtained successfully."

# Create a valid 10x10 PNG fixture for upload
python3 - <<PY > "${TMP_DIR}/sample.png"
import struct, zlib, sys
def png_chunk(chunk_type, data):
    return struct.pack('>I', len(data)) + chunk_type + data + struct.pack('>I', zlib.crc32(chunk_type + data) & 0xffffffff)
w, h = 10, 10
raw = b''.join(b'\x00' + b'\x20\x80\xff' * w for _ in range(h))
png = b'\x89PNG\r\n\x1a\n' + png_chunk(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 2, 0, 0, 0)) + png_chunk(b'IDAT', zlib.compress(raw)) + png_chunk(b'IEND', b'')
sys.stdout.buffer.write(png)
PY

# Create Collection via Legacy PHP API
COL_JSON="$(curl -sf -X POST http://localhost:8081/api/collections \
    -H "Authorization: Bearer ${PHP_TOKEN}" \
    -H 'Content-Type: application/ld+json' \
    -H 'Accept: application/ld+json' \
    -d '{"title":"Legacy Vinyls","visibility":"public"}')"
COL_ID="$(printf '%s' "${COL_JSON}" | python3 -c 'import sys, json; print(json.load(sys.stdin)["id"])')"
echo "Created Legacy PHP collection: ${COL_ID}"

# Upload Collection cover image via Legacy PHP API
COL_IMG_JSON="$(curl -sf -X POST "http://localhost:8081/api/collections/${COL_ID}/image" \
    -H "Authorization: Bearer ${PHP_TOKEN}" \
    -H 'Accept: application/ld+json' \
    -F "file=@${TMP_DIR}/sample.png;type=image/png")"
COL_IMG_PATH="$(printf '%s' "${COL_IMG_JSON}" | python3 -c 'import sys, json; print(json.load(sys.stdin)["image"])')"
echo "Uploaded collection cover image: ${COL_IMG_PATH}"

# Create Item via Legacy PHP API
ITEM_JSON="$(curl -sf -X POST http://localhost:8081/api/items \
    -H "Authorization: Bearer ${PHP_TOKEN}" \
    -H 'Content-Type: application/ld+json' \
    -H 'Accept: application/ld+json' \
    -d "{\"name\":\"Kind of Blue\",\"quantity\":1,\"visibility\":\"public\",\"collection\":\"/api/collections/${COL_ID}\"}")"
ITEM_ID="$(printf '%s' "${ITEM_JSON}" | python3 -c 'import sys, json; print(json.load(sys.stdin)["id"])')"
echo "Created Legacy PHP item: ${ITEM_ID}"

# Upload Item image via Legacy PHP API
ITEM_IMG_JSON="$(curl -sf -X POST "http://localhost:8081/api/items/${ITEM_ID}/image" \
    -H "Authorization: Bearer ${PHP_TOKEN}" \
    -H 'Accept: application/ld+json' \
    -F "file=@${TMP_DIR}/sample.png;type=image/png")"
ITEM_IMG_PATH="$(printf '%s' "${ITEM_IMG_JSON}" | python3 -c 'import sys, json; print(json.load(sys.stdin)["image"])')"
echo "Uploaded item image: ${ITEM_IMG_PATH}"

# Create Custom Datum via Legacy PHP API
DATUM_JSON="$(curl -sf -X POST http://localhost:8081/api/data \
    -H "Authorization: Bearer ${PHP_TOKEN}" \
    -H 'Content-Type: application/ld+json' \
    -H 'Accept: application/ld+json' \
    -d "{\"type\":\"text\",\"label\":\"Artist\",\"value\":\"Miles Davis\",\"visibility\":\"public\",\"item\":\"/api/items/${ITEM_ID}\"}")"
DATUM_ID="$(printf '%s' "${DATUM_JSON}" | python3 -c 'import sys, json; print(json.load(sys.stdin)["id"])')"
echo "Created Legacy PHP datum: ${DATUM_ID}"

# Create priced items in nested collections via Legacy PHP API
php_create() {
    curl -sf -X POST "http://localhost:8081/api/$1" \
        -H "Authorization: Bearer ${PHP_TOKEN}" \
        -H 'Content-Type: application/ld+json' \
        -H 'Accept: application/ld+json' \
        -d "$2" \
        | python3 -c 'import sys, json; print(json.load(sys.stdin)["id"])'
}
php_priced_item() { # collection id, quantity, price, currency
    local item
    item="$(php_create items "{\"name\":\"Priced\",\"quantity\":$2,\"collection\":\"/api/collections/$1\"}")"
    php_create data "{\"type\":\"price\",\"label\":\"Price\",\"value\":\"$3\",\"currency\":\"$4\",\"item\":\"/api/items/${item}\"}" >/dev/null
}
PRICED_ID="$(php_create collections '{"title":"Priced","visibility":"public"}')"
PRICED_CHILD_ID="$(php_create collections "{\"title\":\"Priced child\",\"visibility\":\"public\",\"parent\":\"/api/collections/${PRICED_ID}\"}")"
php_priced_item "${PRICED_CHILD_ID}" 3 10 EUR
php_priced_item "${PRICED_CHILD_ID}" 2 .99 EUR
php_priced_item "${PRICED_CHILD_ID}" 2 500 JPY
php_priced_item "${PRICED_ID}" 1 0.50 EUR

# Names and values with accents. Legacy PHP fills the normalized columns that search uses.
php_create collections '{"title":"Éclairs"}' >/dev/null
ACCENT_ITEM_ID="$(php_create items "{\"name\":\"Crème Brûlée\",\"quantity\":1,\"collection\":\"/api/collections/${COL_ID}\"}")"
php_create data "{\"type\":\"text\",\"label\":\"Place\",\"value\":\"Zürich\",\"item\":\"/api/items/${ACCENT_ITEM_ID}\"}" >/dev/null
php_create data "{\"type\":\"list\",\"label\":\"Names\",\"value\":\"[\\\"Élan\\\",\\\"Straße/Ø\\\"]\",\"item\":\"/api/items/${ACCENT_ITEM_ID}\"}" >/dev/null
php_create tags '{"label":"Déjà vu"}' >/dev/null
php_create albums '{"title":"Fête"}' >/dev/null
php_create wishlists '{"name":"Noël"}' >/dev/null

# Arguments are more columns to show
search_columns() {
    docker exec "${PG_CID}" psql -At -U postgres -d koillection -c "
        SELECT 'collection', id, normalized_title $1 FROM koi_collection
        UNION ALL SELECT 'item', id, normalized_name $1 FROM koi_item
        UNION ALL SELECT 'datum', id, normalized_value $1 FROM koi_datum
        UNION ALL SELECT 'tag', id, normalized_label $1 FROM koi_tag
        UNION ALL SELECT 'album', id, normalized_title $1 FROM koi_album
        UNION ALL SELECT 'wishlist', id, normalized_name $1 FROM koi_wishlist
        ORDER BY 1, 2"
}
PHP_SEARCH_COLUMNS="$(search_columns "")"
for EXPECTED in eclairs 'creme brulee' zurich '["elan","strasse/ø"]' 'deja vu' fete noel; do
    grep -qF "|${EXPECTED}" <<<"${PHP_SEARCH_COLUMNS}"
done

# xmin changes whenever a row is written, even with the same values
collection_totals() {
    docker exec "${PG_CID}" psql -At -U postgres -d koillection -c \
        "SELECT id, xmin, cached_values FROM koi_collection ORDER BY id"
}
PHP_TOTALS="$(collection_totals)"
printf '%s\n' "${PHP_TOTALS}" | python3 -c '
import sys, json
rows = {i: json.loads(v) for i, _, v in (line.split("|", 2) for line in sys.stdin.read().splitlines())}
child = rows["'"${PRICED_CHILD_ID}"'"]["prices"]["publicPrices"]
parent = rows["'"${PRICED_ID}"'"]["prices"]["publicPrices"]
rounded = lambda totals: {c: round(v, 6) for c, v in totals["Price"].items()}
assert rounded(child) == {"EUR": 31.98, "JPY": 1000}, child
# PHP adds doubles here and stores 32.480000000000004. That must not count as a change.
assert rounded(parent) == {"EUR": 32.48, "JPY": 1000}, parent
'
echo "Legacy PHP calculated the price totals."

# Confirm Legacy PHP created log entries
PHP_LOGS_COUNT="$(curl -sf http://localhost:8081/api/logs \
    -H "Authorization: Bearer ${PHP_TOKEN}" \
    -H 'Accept: application/ld+json' \
    | python3 -c 'import sys, json; print(json.load(sys.stdin)["totalItems"])')"
echo "Legacy PHP log entries: ${PHP_LOGS_COUNT}"
test "${PHP_LOGS_COUNT}" -ge 2

echo "=== [Drop-In Test] 3/7: Extracting Legacy PHP encrypted JWT keypair & stopping Legacy PHP ==="
mkdir -p "${TMP_DIR}/jwt"
docker cp "${PHP_CID}:/app/public/config/jwt/private.pem" "${TMP_DIR}/jwt/private.pem"
docker cp "${PHP_CID}:/app/public/config/jwt/public.pem" "${TMP_DIR}/jwt/public.pem"
"${COMPOSE[@]}" --profile legacy-php stop koillection-legacy

# A date format that earlier versions of koillection-rs offered, and one of Legacy PHP
docker exec "${PG_CID}" psql -v ON_ERROR_STOP=1 -U postgres -d koillection \
    -c "UPDATE koi_user SET date_format = 'd.m.Y' WHERE username = 'special0'" \
    -c "UPDATE koi_user SET date_format = 'm/d/Y' WHERE username = 'special1'"

echo "=== [Drop-In Test] 4/7: Booting koillection-rs against the exact Legacy PHP DB, /uploads & JWT keys ==="
"${COMPOSE[@]}" --profile rust-yew build --build-arg BUILD="${1:-release}" koillection-rust
"${COMPOSE[@]}" --profile rust-yew up -d --no-start koillection-rust
RUST_CID="$("${COMPOSE[@]}" ps -aq koillection-rust)"
docker cp "${TMP_DIR}/jwt/private.pem" "${RUST_CID}:/app/config/jwt/private.pem"
docker cp "${TMP_DIR}/jwt/public.pem" "${RUST_CID}:/app/config/jwt/public.pem"
"${COMPOSE[@]}" --profile rust-yew up -d --wait koillection-rust

echo "=== [Drop-In Test] 5/7: Verifying Drop-In Parity on koillection-rs (http://localhost:8082) ==="
# 0. The first start recalculates the totals. Nothing changed, so no collection is written.
RUST_TOTALS="$(collection_totals)"
if [ "${RUST_TOTALS}" != "${PHP_TOTALS}" ]; then
    echo "ERROR: The first start of koillection-rs changed the totals of Legacy PHP"
    diff <(echo "${PHP_TOTALS}") <(echo "${RUST_TOTALS}") || true
    exit 1
fi
echo "PASS: Price totals of Legacy PHP are unchanged after the first start."

DATE_FORMATS="$(docker exec "${PG_CID}" psql -At -U postgres -d koillection \
    -c "SELECT string_agg(date_format, ' ' ORDER BY username) FROM koi_user WHERE username IN ('special0', 'special1')")"
if [ "${DATE_FORMATS}" != "d-m-Y m/d/Y" ]; then
    echo "ERROR: The date formats after the first start are ${DATE_FORMATS}, expected d-m-Y m/d/Y"
    exit 1
fi
echo "PASS: Only the date format that Legacy PHP does not know was changed."

# 1. Authenticate using existing Legacy PHP password hash & Legacy PHP encrypted JWT keypair
RUST_TOKEN="$(curl -sf -X POST http://localhost:8082/api/authentication_token \
    -H 'Content-Type: application/json' \
    -H 'Accept: application/json' \
    -d "{\"username\":\"dropin_admin\",\"password\":\"${ADMIN_PASS}\"}" \
    | python3 -c 'import sys, json; print(json.load(sys.stdin)["token"])')"
test -n "${RUST_TOKEN}"
echo "PASS: Authenticated on koillection-rs with Legacy PHP password hash & JWT keypair."

# Long, non-ASCII and NUL passwords: hashes of each version must work in the other
PHP_IMAGE="$(docker inspect -f '{{.Image}}' "${PHP_CID}")"
for i in "${!SPECIAL_PASSWORDS[@]}"; do
    PASSWORD="${SPECIAL_PASSWORDS[$i]}"
    SPECIAL_TOKEN="$(curl -sf -X POST http://localhost:8082/api/authentication_token \
        -H 'Content-Type: application/json' \
        -H 'Accept: application/json' \
        -d "{\"username\":\"special${i}\",\"password\":${PASSWORD}}" \
        | python3 -c 'import sys, json; print(json.load(sys.stdin)["token"])')"
    NEW_PASSWORD="${PASSWORD%\"} new\""
    curl -sf -X PATCH http://localhost:8082/api/me \
        -H "Authorization: Bearer ${SPECIAL_TOKEN}" \
        -H 'Content-Type: application/json' \
        -d "{\"password\":${NEW_PASSWORD},\"currentPassword\":${PASSWORD}}" > /dev/null
    RUST_HASH="$(docker exec "${PG_CID}" psql -At -U postgres -d koillection \
        -c "SELECT password FROM koi_user WHERE username = 'special${i}'")"
    for CHECK in "valid ${NEW_PASSWORD}" "invalid ${PASSWORD}"; do
        RESULT="$(docker run --rm --entrypoint php "${PHP_IMAGE}" -r "${PHP_HASHER}" -- \
            verify "${RUST_HASH}" "${CHECK#* }")"
        if [ "${RESULT}" != "${CHECK%% *}" ]; then
            echo "ERROR: Legacy PHP finds password ${i} set by koillection-rs ${RESULT}, expected ${CHECK%% *}"
            exit 1
        fi
    done
done
echo "PASS: Long, non-ASCII and NUL passwords work in both versions."

# 2. Verify Legacy PHP's token is ALSO accepted by koillection-rs (same RSA keypair!)
curl -sf http://localhost:8082/api/collections \
    -H "Authorization: Bearer ${PHP_TOKEN}" \
    -H 'Accept: application/ld+json' > /dev/null
echo "PASS: Token minted by Legacy PHP is accepted directly by koillection-rs."

# The same token must not be exchangeable for a longer login
PHP_REFRESH_STATUS="$(curl -s -o /dev/null -w '%{http_code}' -X POST http://localhost:8082/api/auth/refresh \
    -H "Authorization: Bearer ${PHP_TOKEN}" \
    -H 'Accept: application/json')"
if [ "${PHP_REFRESH_STATUS}" != "401" ]; then
    echo "ERROR: Refreshing a Legacy PHP token returned ${PHP_REFRESH_STATUS}, expected 401"
    exit 1
fi
echo "PASS: Token minted by Legacy PHP cannot be refreshed."

# 3. Verify Collection & cover image served from shared /uploads
RUST_COL="$(curl -sf "http://localhost:8082/api/collections/${COL_ID}" \
    -H "Authorization: Bearer ${RUST_TOKEN}" \
    -H 'Accept: application/ld+json')"
printf '%s' "${RUST_COL}" | python3 -c '
import sys, json
d = json.load(sys.stdin)
assert d["title"] == "Legacy Vinyls", d
assert d["image"] == "'"${COL_IMG_PATH}"'", d
'
curl -sf "http://localhost:8082/${COL_IMG_PATH}" -o /dev/null
echo "PASS: Collection and cover image served cleanly."

# 4. Verify Item, image & custom datum
RUST_ITEM="$(curl -sf "http://localhost:8082/api/items/${ITEM_ID}" \
    -H "Authorization: Bearer ${RUST_TOKEN}" \
    -H 'Accept: application/ld+json')"
printf '%s' "${RUST_ITEM}" | python3 -c '
import sys, json
d = json.load(sys.stdin)
assert d["name"] == "Kind of Blue", d
assert d["image"] == "'"${ITEM_IMG_PATH}"'", d
'
curl -sf "http://localhost:8082/${ITEM_IMG_PATH}" -o /dev/null

RUST_DATA="$(curl -sf "http://localhost:8082/api/items/${ITEM_ID}/data" \
    -H "Authorization: Bearer ${RUST_TOKEN}" \
    -H 'Accept: application/ld+json')"
printf '%s' "${RUST_DATA}" | python3 -c '
import sys, json
d = json.load(sys.stdin)
assert d["totalItems"] == 1, d
assert d["member"][0]["label"] == "Artist", d
assert d["member"][0]["value"] == "Miles Davis", d
'
echo "PASS: Item, image, and custom datum served cleanly."

# 5. Verify Logs preserved with App\Entity\* object_class
RUST_LOGS="$(curl -sf http://localhost:8082/api/logs \
    -H "Authorization: Bearer ${RUST_TOKEN}" \
    -H 'Accept: application/ld+json')"
printf '%s' "${RUST_LOGS}" | python3 -c '
import sys, json
d = json.load(sys.stdin)
assert d["totalItems"] >= 2, d
classes = {m["objectClass"] for m in d["member"]}
assert "App\\Entity\\Collection" in classes, classes
assert "App\\Entity\\Item" in classes, classes
'
echo "PASS: Legacy PHP logs preserved accurately."

echo "=== [Drop-In Test] 6/7: Verifying CLI maintenance subcommands inside koillection-rs container ==="
docker exec "${RUST_CID}" koillection-rs refresh-cached-values
docker exec "${RUST_CID}" koillection-rs regenerate-logs
CLEANUP_OUT="$(docker exec "${RUST_CID}" koillection-rs clean-up --dry-run 2>&1)"
echo "${CLEANUP_OUT}"
printf '%s\n' "${CLEANUP_OUT}" | sed 's/\x1b\[[0-9;]*m//g' | grep -q "orphaned=0"
echo "PASS: CLI maintenance subcommands succeeded with 0 orphaned files."

# Arguments are options of `docker restart`
restart_rust() {
    docker restart "$@" "${RUST_CID}" >/dev/null
    for _ in $(seq 1 30); do
        if curl -sf http://localhost:8082/api/config/public >/dev/null 2>&1; then
            return 0
        fi
        sleep 1
    done
    echo "ERROR: koillection-rs did not start again"
    return 1
}

echo "=== [Drop-In Test] 7/7: Restarting koillection-rs with interrupted imports and GitHub Pages exports ==="
# 1. Imports that were waiting or running when the server stopped
docker exec -i "${PG_CID}" psql -v ON_ERROR_STOP=1 -U postgres -d koillection <<SQL
UPDATE koi_configuration SET value = '1' WHERE label = 'enable-import';
INSERT INTO koi_import (
    id, collection_id, owner_id, filename, status, total_rows, processed_rows,
    imported_items, errors, created_at
) VALUES
    ('01950000-0000-7000-8000-000000000021', '${COL_ID}', '${USER_ID}', 'running.csv', 'processing',
     40, 20, 20, '[{"lines":[3],"message":"kept"}]', NOW()),
    ('01950000-0000-7000-8000-000000000022', '${COL_ID}', '${USER_ID}', 'queued.csv', 'pending',
     40, 0, 0, '[]', NOW()),
    ('01950000-0000-7000-8000-000000000023', '${COL_ID}', '${USER_ID}', 'finished.csv', 'done',
     40, 40, 40, '[]', NOW());
SQL

# 2. An export that was running, next to exports in every other state
docker exec -i "${PG_CID}" psql -v ON_ERROR_STOP=1 -U postgres -d koillection <<SQL
INSERT INTO koi_user
SELECT (jsonb_populate_record(u, jsonb_build_object(
    'id', '01950000-0000-7000-8000-0000000001' || n, 'username', 'export' || n, 'email', 'export' || n,
    'collections_display_configuration_id', NULL, 'wishlists_display_configuration_id', NULL,
    'albums_display_configuration_id', NULL))).*
FROM koi_user u, generate_series(10, 18) n WHERE u.id = '${USER_ID}';
INSERT INTO koi_github_pages_config (id, owner_id, last_export_status, last_export_error, created_at)
SELECT u.id, u.id, s.status, s.error, NOW()
FROM (VALUES ('export10', 'running', NULL), ('export11', 'needs_confirmation', 'kept'),
             ('export12', 'success', NULL), ('export13', NULL, NULL)) s (username, status, error)
JOIN koi_user u ON u.username = s.username;

-- Exports with a stored request. Without an access token they fail as soon as they run.
INSERT INTO koi_github_pages_config (
    id, owner_id, repo_url, debounce_seconds, enabled, last_export_status, pending_change,
    pending_manual_export, pending_retried, created_at)
SELECT u.id, u.id, 'https://git.invalid/site.git', 5, s.enabled, s.status, s.change, s.manual,
       s.retried, NOW()
FROM (VALUES
    ('export14', true, 'running', '${USER_ID}', NULL, false), -- interrupted
    ('export15', true, 'running', '${USER_ID}', '${USER_ID}', true), -- interrupted for the second time
    ('export16', false, 'success', NULL, '${USER_ID}', false), -- manual, automatic exports are off
    ('export17', false, 'success', '${USER_ID}', NULL, false), -- automatic, switched off since
    ('export18', true, 'success', '${USER_ID}', '${USER_ID}', false) -- the user is disabled
) s (username, enabled, status, change, manual, retried)
JOIN koi_user u ON u.username = s.username;
UPDATE koi_user SET enabled = false WHERE username = 'export18';
SQL
# A killed server can leave a private key behind
docker exec "${RUST_CID}" sh -c 'mkdir /tmp/koillection-git-1-old && touch /tmp/koillection-git-1-old/deploy_key'
"${COMPOSE[@]}" --profile rust-yew restart koillection-rust
"${COMPOSE[@]}" --profile rust-yew up -d --wait --no-recreate koillection-rust

curl -sf http://localhost:8082/api/imports \
    -H "Authorization: Bearer ${RUST_TOKEN}" \
    -H 'Accept: application/json' | python3 -c '
import sys, json
jobs = {j["filename"]: j for j in json.load(sys.stdin)}
assert {n: j["status"] for n, j in jobs.items()} == {
    "running.csv": "failed", "queued.csv": "failed", "finished.csv": "done"}, jobs
messages = [e["message"] for e in jobs["running.csv"]["errors"]]
assert messages[0] == "kept" and "restarted" in messages[1], jobs
assert jobs["running.csv"]["finishedAt"], jobs
assert jobs["finished.csv"]["errors"] == [], jobs
'
echo "PASS: Interrupted imports are shown as failed after a restart."

# Waits until the exports are in the expected states
expect_exports() {
    local exports
    for _ in $(seq 1 30); do
        exports="$(docker exec "${PG_CID}" psql -At -U postgres -d koillection -c "
            SELECT string_agg(concat_ws(':', COALESCE(last_export_status, 'none'), last_export_error,
                                        last_export_at IS NOT NULL,
                                        CASE WHEN pending_change IS NOT NULL THEN 'change' END,
                                        CASE WHEN pending_manual_export IS NOT NULL THEN 'manual' END),
                              '|' ORDER BY owner_id)
            FROM koi_github_pages_config WHERE $1")"
        if [ "${exports}" = "$2" ]; then
            return 0
        fi
        sleep 1
    done
    echo "ERROR: Export states after the restart are ${exports}, expected $2"
    return 1
}
STOPPED="error:The server stopped before the export finished:t"
RAN="error:GitHub Personal Access Token (PAT) is not configured:t"
expect_exports "repo_url = ''" "${STOPPED}|needs_confirmation:kept:f|success:f|none:f"
expect_exports "repo_url <> ''" "${RAN}|${STOPPED}|${RAN}|success:f:change|success:f:change:manual"
if docker exec "${RUST_CID}" test -e /tmp/koillection-git-1-old; then
    echo "ERROR: The temporary directory of the earlier server is still there"
    exit 1
fi
echo "PASS: Only interrupted exports were marked as failed, and their files were removed."

# 3. An edit and a manual request right before the server is killed
docker exec -i "${PG_CID}" psql -v ON_ERROR_STOP=1 -U postgres -d koillection <<SQL
UPDATE koi_github_pages_config SET last_export_status = 'success', last_export_error = NULL,
    last_export_at = NULL WHERE repo_url <> '';
INSERT INTO koi_github_pages_config (id, owner_id, repo_url, debounce_seconds, enabled, created_at)
VALUES ('${USER_ID}', '${USER_ID}', 'https://git.invalid/site.git', 10, true, NOW());
SQL
curl -sf -X PATCH "http://localhost:8082/api/collections/${COL_ID}" \
    -H "Authorization: Bearer ${RUST_TOKEN}" \
    -H 'Content-Type: application/json' \
    -d '{"title":"Legacy Vinyls"}' >/dev/null
restart_rust -t 0
expect_exports "owner_id = '${USER_ID}'" "none:f:change"
expect_exports "owner_id = '${USER_ID}'" "${RAN}"

docker exec "${PG_CID}" psql -v ON_ERROR_STOP=1 -U postgres -d koillection -c "
    UPDATE koi_github_pages_config SET enabled = false, last_export_status = NULL,
        last_export_error = NULL, last_export_at = NULL WHERE owner_id = '${USER_ID}'"
curl -sf -X POST http://localhost:8082/api/exports/github-pages/trigger \
    -H "Authorization: Bearer ${RUST_TOKEN}" \
    -H 'Content-Type: application/json' -d '{}' >/dev/null
restart_rust -t 0
expect_exports "owner_id = '${USER_ID}'" "${RAN}"

# The exports of the first restart did not run again
expect_exports "repo_url <> '' AND owner_id <> '${USER_ID}'" \
    "success:f|success:f|success:f|success:f:change|success:f:change:manual"
docker exec "${PG_CID}" psql -v ON_ERROR_STOP=1 -U postgres -d koillection -c "
    DELETE FROM koi_github_pages_config WHERE owner_id = '${USER_ID}'"
echo "PASS: Waiting and interrupted exports ran once after a restart."

echo "=== [Drop-In Test] Extra: Filling the search columns of a database from before Koillection 1.9.1 ==="
wait_for_search_columns() {
    for _ in $(seq 1 30); do
        if [ "$(docker exec "${PG_CID}" psql -At -U postgres -d koillection \
            -c "SELECT COUNT(*) FROM koi_data_upgrade WHERE name = 'search-columns'")" = "1" ]; then
            return 0
        fi
        sleep 1
    done
    echo "ERROR: The search columns were not completed"
    return 1
}
expect_search_columns() { # expected, actual, message
    if [ "$1" != "$2" ]; then
        echo "ERROR: $3 (< expected, > actual)"
        diff <(echo "$1") <(echo "$2") || true
        exit 1
    fi
}
wait_for_search_columns
expect_search_columns "${PHP_SEARCH_COLUMNS}" "$(search_columns "")" "The search columns of Legacy PHP changed"

# Without the columns and the record of applied migrations, the next start sees an old database
docker stop "${RUST_CID}" >/dev/null
docker exec "${PG_CID}" psql -v ON_ERROR_STOP=1 -U postgres -d koillection -c "
    DROP TABLE _sqlx_migrations, koi_data_upgrade;
    ALTER TABLE koi_collection DROP COLUMN normalized_title;
    ALTER TABLE koi_item DROP COLUMN normalized_name;
    ALTER TABLE koi_datum DROP COLUMN normalized_value;
    ALTER TABLE koi_tag DROP COLUMN normalized_label;
    ALTER TABLE koi_album DROP COLUMN normalized_title;
    ALTER TABLE koi_wishlist DROP COLUMN normalized_name"
UPDATE_TIMES="$(docker exec "${PG_CID}" psql -At -U postgres -d koillection \
    -c "SELECT id, updated_at FROM koi_item ORDER BY id")"
LOG_COUNT="$(docker exec "${PG_CID}" psql -At -U postgres -d koillection -c "SELECT COUNT(*) FROM koi_log")"
restart_rust
wait_for_search_columns
expect_search_columns "${PHP_SEARCH_COLUMNS}" "$(search_columns "")" "The search columns differ from those of Legacy PHP"
test "${UPDATE_TIMES}" = "$(docker exec "${PG_CID}" psql -At -U postgres -d koillection \
    -c "SELECT id, updated_at FROM koi_item ORDER BY id")"
test "${LOG_COUNT}" = "$(docker exec "${PG_CID}" psql -At -U postgres -d koillection -c "SELECT COUNT(*) FROM koi_log")"
FOUND_ITEMS="$(curl -sf "http://localhost:8082/api/items?name=creme%20brulee" \
    -H "Authorization: Bearer ${RUST_TOKEN}" \
    -H 'Accept: application/ld+json' \
    | python3 -c 'import sys, json; print([m["name"] for m in json.load(sys.stdin)["member"]])')"
test "${FOUND_ITEMS}" = "['Crème Brûlée']"
echo "PASS: The search columns of an old database are filled as by Legacy PHP."

# The next start changes nothing, not even when it checks all rows again. After an interruption,
# it corrects what is left.
# Every start writes the totals of albums and wishlists.
written_rows() {
    search_columns ", xmin" | grep -v '^album\|^wishlist'
}
WRITTEN_ROWS="$(written_rows)"
restart_rust
expect_search_columns "${WRITTEN_ROWS}" "$(written_rows)" "A second start wrote rows"
docker exec "${PG_CID}" psql -v ON_ERROR_STOP=1 -U postgres -d koillection -c "DELETE FROM koi_data_upgrade"
restart_rust
wait_for_search_columns
expect_search_columns "${WRITTEN_ROWS}" "$(written_rows)" "Checking the search columns wrote correct rows"

# A user renames the item while the server wants to correct the old name
docker exec "${PG_CID}" psql -v ON_ERROR_STOP=1 -U postgres -d koillection \
    -c "UPDATE koi_item SET normalized_name = LOWER(name)" -c "DELETE FROM koi_data_upgrade"
docker exec "${PG_CID}" psql -v ON_ERROR_STOP=1 -U postgres -d koillection -c "
    BEGIN;
    UPDATE koi_item SET name = 'Flambé', normalized_name = 'flambe' WHERE id = '${ACCENT_ITEM_ID}';
    SELECT pg_sleep(12);
    COMMIT" >/dev/null &
RENAME_PID=$!
sleep 1
restart_rust
test "$(docker exec "${PG_CID}" psql -At -U postgres -d koillection -c "SELECT COUNT(*) FROM koi_data_upgrade")" = "0"
wait "${RENAME_PID}"
wait_for_search_columns
expect_search_columns "${PHP_SEARCH_COLUMNS/creme brulee/flambe}" "$(search_columns "")" "The search columns after a simultaneous change"
echo "PASS: The search columns are filled once, and changes at the same time are kept."

echo "=== [Drop-In Test] Extra: Verifying APP_SECRET handling at startup ==="
RUST_IMAGE="$(docker inspect -f '{{.Image}}' "${RUST_CID}")"
if NO_SECRET_OUT="$(docker run --rm "${RUST_IMAGE}" serve 2>&1)"; then
    echo "ERROR: koillection-rs started without APP_SECRET"
    exit 1
fi
printf '%s\n' "${NO_SECRET_OUT}" | grep -q "APP_SECRET is not set"
echo "PASS: koillection-rs refuses to start without APP_SECRET."

# "example-token", encrypted with the old public default and with a secret nobody has any more
OLD_DEFAULT_CREDENTIAL="enc:v1:X29mVYq/ECFtxAhf/twfXxPyW3uxxrXBOSWoE/Exex5DXJOG9Y5HKn0="
LOST_CREDENTIAL="enc:v1:73GuUonZCO2yM1nh11EFIwdPlpQlt/ML6NekH6h2Ttlw1UHWC0zhXBQ="
docker exec -i "${PG_CID}" psql -v ON_ERROR_STOP=1 -U postgres -d koillection <<SQL
INSERT INTO koi_github_pages_config (id, owner_id, pat_token, ssh_private_key, created_at)
VALUES ('01950000-0000-7000-8000-000000000020', '${USER_ID}',
        '${OLD_DEFAULT_CREDENTIAL}', '${LOST_CREDENTIAL}', NOW());
SQL
stored_credential() {
    docker exec "${PG_CID}" psql -U postgres -d koillection -tAc \
        "SELECT $1 FROM koi_github_pages_config WHERE owner_id = '${USER_ID}'"
}
restart_rust
REENCRYPTED="$(stored_credential pat_token)"
[[ "${REENCRYPTED}" == enc:v1:* ]]
test "${REENCRYPTED}" != "${OLD_DEFAULT_CREDENTIAL}"
test "$(stored_credential ssh_private_key)" = "${LOST_CREDENTIAL}"
restart_rust
test "$(stored_credential pat_token)" = "${REENCRYPTED}"
echo "PASS: Credentials with the old default secret are re-encrypted once, unreadable ones are kept."

echo "=== Drop-In Parity Test PASSED 100%! ==="
