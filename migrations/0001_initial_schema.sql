-- Koillection PostgreSQL Baseline Schema (v1.9.1 Parity)
-- Fully idempotent: safe to run against a fresh database OR an existing Koillection v1.9.1 PostgreSQL database.
-- Tolerates existing doctrine_migration_version and doctrine_messenger_message tables.
-- Reproduces all 25 entity koi_* tables + 2 join tables = 27 koi_* tables.

-- 1. koi_user
CREATE TABLE IF NOT EXISTS koi_user (
    id CHAR(36) NOT NULL,
    collections_display_configuration_id CHAR(36) DEFAULT NULL,
    wishlists_display_configuration_id CHAR(36) DEFAULT NULL,
    albums_display_configuration_id CHAR(36) DEFAULT NULL,
    username VARCHAR(32) NOT NULL,
    email VARCHAR(255) NOT NULL,
    password VARCHAR(255) NOT NULL,
    avatar VARCHAR(255) DEFAULT NULL,
    enabled BOOLEAN NOT NULL,
    roles JSON NOT NULL,
    currency VARCHAR(3) NOT NULL,
    locale VARCHAR(5) NOT NULL,
    timezone VARCHAR(50) NOT NULL,
    date_format VARCHAR(10) NOT NULL,
    first_day_of_week SMALLINT DEFAULT 1 NOT NULL,
    disk_space_allowed BIGINT DEFAULT 536870912 NOT NULL,
    visibility VARCHAR(10) NOT NULL,
    last_date_of_activity DATE DEFAULT NULL,
    theme VARCHAR(255) DEFAULT 'browser' NOT NULL,
    wishlists_feature_enabled BOOLEAN DEFAULT TRUE NOT NULL,
    tags_feature_enabled BOOLEAN DEFAULT TRUE NOT NULL,
    signs_feature_enabled BOOLEAN DEFAULT TRUE NOT NULL,
    albums_feature_enabled BOOLEAN DEFAULT TRUE NOT NULL,
    loans_feature_enabled BOOLEAN DEFAULT TRUE NOT NULL,
    templates_feature_enabled BOOLEAN DEFAULT TRUE NOT NULL,
    history_feature_enabled BOOLEAN DEFAULT TRUE NOT NULL,
    statistics_feature_enabled BOOLEAN DEFAULT TRUE NOT NULL,
    scraping_feature_enabled BOOLEAN DEFAULT TRUE NOT NULL,
    import_feature_enabled BOOLEAN DEFAULT TRUE NOT NULL,
    search_in_data_by_default_enabled BOOLEAN DEFAULT FALSE NOT NULL,
    display_items_name_in_grid_view BOOLEAN DEFAULT FALSE NOT NULL,
    search_results_display_mode VARCHAR(255) NOT NULL,
    created_at TIMESTAMP(0) WITHOUT TIME ZONE NOT NULL,
    updated_at TIMESTAMP(0) WITHOUT TIME ZONE DEFAULT NULL,
    PRIMARY KEY (id)
);

CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_user_username ON koi_user (username);
CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_user_email ON koi_user (email);
CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_user_avatar ON koi_user (avatar);
CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_user_collections_dc ON koi_user (collections_display_configuration_id);
CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_user_wishlists_dc ON koi_user (wishlists_display_configuration_id);
CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_user_albums_dc ON koi_user (albums_display_configuration_id);
CREATE INDEX IF NOT EXISTS idx_user_visibility ON koi_user (visibility);

-- 2. koi_display_configuration
CREATE TABLE IF NOT EXISTS koi_display_configuration (
    id CHAR(36) NOT NULL,
    owner_id CHAR(36) DEFAULT NULL,
    label VARCHAR(255) DEFAULT NULL,
    display_mode VARCHAR(4) NOT NULL,
    sorting_property VARCHAR(255) DEFAULT NULL,
    sorting_type VARCHAR(15) DEFAULT NULL,
    sorting_direction VARCHAR(255) NOT NULL,
    show_visibility BOOLEAN DEFAULT TRUE NOT NULL,
    show_actions BOOLEAN DEFAULT TRUE NOT NULL,
    show_number_of_children BOOLEAN DEFAULT TRUE NOT NULL,
    show_number_of_items BOOLEAN DEFAULT TRUE NOT NULL,
    show_item_quantities BOOLEAN DEFAULT FALSE NOT NULL,
    columns JSON DEFAULT NULL,
    created_at TIMESTAMP(0) WITHOUT TIME ZONE NOT NULL,
    updated_at TIMESTAMP(0) WITHOUT TIME ZONE DEFAULT NULL,
    PRIMARY KEY (id)
);

CREATE INDEX IF NOT EXISTS idx_koi_display_configuration_owner ON koi_display_configuration (owner_id);

-- 3. koi_configuration
CREATE TABLE IF NOT EXISTS koi_configuration (
    id CHAR(36) NOT NULL,
    label VARCHAR(255) NOT NULL,
    value TEXT DEFAULT NULL,
    created_at TIMESTAMP(0) WITHOUT TIME ZONE NOT NULL,
    updated_at TIMESTAMP(0) WITHOUT TIME ZONE DEFAULT NULL,
    PRIMARY KEY (id)
);

CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_configuration_label ON koi_configuration (label);

-- 4. koi_choice_list
CREATE TABLE IF NOT EXISTS koi_choice_list (
    id CHAR(36) NOT NULL,
    owner_id CHAR(36) DEFAULT NULL,
    name VARCHAR(255) NOT NULL,
    choices JSON NOT NULL,
    created_at TIMESTAMP(0) WITHOUT TIME ZONE NOT NULL,
    updated_at TIMESTAMP(0) WITHOUT TIME ZONE DEFAULT NULL,
    PRIMARY KEY (id)
);

CREATE INDEX IF NOT EXISTS idx_koi_choice_list_owner ON koi_choice_list (owner_id);

-- 5. koi_template
CREATE TABLE IF NOT EXISTS koi_template (
    id CHAR(36) NOT NULL,
    owner_id CHAR(36) DEFAULT NULL,
    name VARCHAR(255) NOT NULL,
    created_at TIMESTAMP(0) WITHOUT TIME ZONE NOT NULL,
    updated_at TIMESTAMP(0) WITHOUT TIME ZONE DEFAULT NULL,
    PRIMARY KEY (id)
);

CREATE INDEX IF NOT EXISTS idx_koi_template_owner ON koi_template (owner_id);

-- 6. koi_field
CREATE TABLE IF NOT EXISTS koi_field (
    id CHAR(36) NOT NULL,
    choice_list_id CHAR(36) DEFAULT NULL,
    template_id CHAR(36) DEFAULT NULL,
    owner_id CHAR(36) DEFAULT NULL,
    name VARCHAR(255) NOT NULL,
    position INT NOT NULL,
    type VARCHAR(15) NOT NULL,
    visibility VARCHAR(10) NOT NULL,
    PRIMARY KEY (id)
);

CREATE INDEX IF NOT EXISTS idx_koi_field_choice_list ON koi_field (choice_list_id);
CREATE INDEX IF NOT EXISTS idx_koi_field_template ON koi_field (template_id);
CREATE INDEX IF NOT EXISTS idx_koi_field_owner ON koi_field (owner_id);

-- 7. koi_collection
CREATE TABLE IF NOT EXISTS koi_collection (
    id CHAR(36) NOT NULL,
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
    scraped_from_url TEXT DEFAULT NULL,
    created_at TIMESTAMP(0) WITHOUT TIME ZONE NOT NULL,
    updated_at TIMESTAMP(0) WITHOUT TIME ZONE DEFAULT NULL,
    PRIMARY KEY (id)
);

CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_collection_children_dc ON koi_collection (children_display_configuration_id);
CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_collection_items_dc ON koi_collection (items_display_configuration_id);
CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_collection_image ON koi_collection (image);
CREATE INDEX IF NOT EXISTS idx_koi_collection_parent ON koi_collection (parent_id);
CREATE INDEX IF NOT EXISTS idx_koi_collection_owner ON koi_collection (owner_id);
CREATE INDEX IF NOT EXISTS idx_koi_collection_default_template ON koi_collection (items_default_template_id);
CREATE INDEX IF NOT EXISTS idx_collection_final_visibility ON koi_collection (final_visibility);

-- 8. koi_item
CREATE TABLE IF NOT EXISTS koi_item (
    id CHAR(36) NOT NULL,
    collection_id CHAR(36) DEFAULT NULL,
    owner_id CHAR(36) DEFAULT NULL,
    name VARCHAR(255) NOT NULL,
    normalized_name VARCHAR(255) DEFAULT NULL,
    quantity INT NOT NULL,
    description TEXT DEFAULT NULL,
    image VARCHAR(255) DEFAULT NULL,
    image_small_thumbnail VARCHAR(255) DEFAULT NULL,
    image_large_thumbnail VARCHAR(255) DEFAULT NULL,
    seen_counter INT NOT NULL,
    visibility VARCHAR(10) NOT NULL,
    parent_visibility VARCHAR(10) DEFAULT NULL,
    final_visibility VARCHAR(10) NOT NULL,
    scraped_from_url TEXT DEFAULT NULL,
    created_at TIMESTAMP(0) WITHOUT TIME ZONE NOT NULL,
    updated_at TIMESTAMP(0) WITHOUT TIME ZONE DEFAULT NULL,
    PRIMARY KEY (id)
);

CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_item_image ON koi_item (image);
CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_item_image_small ON koi_item (image_small_thumbnail);
CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_item_image_large ON koi_item (image_large_thumbnail);
CREATE INDEX IF NOT EXISTS idx_koi_item_collection ON koi_item (collection_id);
CREATE INDEX IF NOT EXISTS idx_koi_item_owner ON koi_item (owner_id);
CREATE INDEX IF NOT EXISTS idx_item_final_visibility ON koi_item (final_visibility);

-- 9. koi_datum
CREATE TABLE IF NOT EXISTS koi_datum (
    id CHAR(36) NOT NULL,
    item_id CHAR(36) DEFAULT NULL,
    collection_id CHAR(36) DEFAULT NULL,
    choice_list_id CHAR(36) DEFAULT NULL,
    owner_id CHAR(36) DEFAULT NULL,
    type VARCHAR(15) NOT NULL,
    label VARCHAR(255) DEFAULT NULL,
    value TEXT DEFAULT NULL,
    normalized_value TEXT DEFAULT NULL,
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
    created_at TIMESTAMP(0) WITHOUT TIME ZONE NOT NULL,
    updated_at TIMESTAMP(0) WITHOUT TIME ZONE DEFAULT NULL,
    PRIMARY KEY (id)
);

CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_datum_image ON koi_datum (image);
CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_datum_image_small ON koi_datum (image_small_thumbnail);
CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_datum_image_large ON koi_datum (image_large_thumbnail);
CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_datum_file ON koi_datum (file);
CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_datum_video ON koi_datum (video);
CREATE INDEX IF NOT EXISTS idx_koi_datum_item ON koi_datum (item_id);
CREATE INDEX IF NOT EXISTS idx_koi_datum_collection ON koi_datum (collection_id);
CREATE INDEX IF NOT EXISTS idx_koi_datum_choice_list ON koi_datum (choice_list_id);
CREATE INDEX IF NOT EXISTS idx_koi_datum_owner ON koi_datum (owner_id);
CREATE INDEX IF NOT EXISTS idx_datum_label ON koi_datum (label);
CREATE INDEX IF NOT EXISTS idx_datum_final_visibility ON koi_datum (final_visibility);

-- 10. koi_tag_category
CREATE TABLE IF NOT EXISTS koi_tag_category (
    id CHAR(36) NOT NULL,
    owner_id CHAR(36) DEFAULT NULL,
    label VARCHAR(255) NOT NULL,
    description TEXT DEFAULT NULL,
    color VARCHAR(7) NOT NULL,
    created_at TIMESTAMP(0) WITHOUT TIME ZONE NOT NULL,
    updated_at TIMESTAMP(0) WITHOUT TIME ZONE DEFAULT NULL,
    PRIMARY KEY (id)
);

CREATE INDEX IF NOT EXISTS idx_koi_tag_category_owner ON koi_tag_category (owner_id);

-- 11. koi_tag
CREATE TABLE IF NOT EXISTS koi_tag (
    id CHAR(36) NOT NULL,
    owner_id CHAR(36) DEFAULT NULL,
    category_id CHAR(36) DEFAULT NULL,
    items_display_configuration_id CHAR(36) DEFAULT NULL,
    label VARCHAR(255) NOT NULL,
    normalized_label VARCHAR(255) DEFAULT NULL,
    description TEXT DEFAULT NULL,
    image VARCHAR(255) DEFAULT NULL,
    image_small_thumbnail VARCHAR(255) DEFAULT NULL,
    seen_counter INT NOT NULL,
    visibility VARCHAR(10) NOT NULL,
    created_at TIMESTAMP(0) WITHOUT TIME ZONE NOT NULL,
    updated_at TIMESTAMP(0) WITHOUT TIME ZONE DEFAULT NULL,
    PRIMARY KEY (id)
);

CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_tag_image ON koi_tag (image);
CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_tag_image_small ON koi_tag (image_small_thumbnail);
CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_tag_items_dc ON koi_tag (items_display_configuration_id);
CREATE INDEX IF NOT EXISTS idx_koi_tag_owner ON koi_tag (owner_id);
CREATE INDEX IF NOT EXISTS idx_koi_tag_category ON koi_tag (category_id);
CREATE INDEX IF NOT EXISTS idx_tag_visibility ON koi_tag (visibility);

-- 12. koi_item_tag (join table)
CREATE TABLE IF NOT EXISTS koi_item_tag (
    item_id CHAR(36) NOT NULL,
    tag_id CHAR(36) NOT NULL,
    PRIMARY KEY (item_id, tag_id)
);

CREATE INDEX IF NOT EXISTS idx_koi_item_tag_item ON koi_item_tag (item_id);
CREATE INDEX IF NOT EXISTS idx_koi_item_tag_tag ON koi_item_tag (tag_id);

-- 13. koi_item_related_item (join table)
CREATE TABLE IF NOT EXISTS koi_item_related_item (
    item_id CHAR(36) NOT NULL,
    related_item_id CHAR(36) NOT NULL,
    PRIMARY KEY (item_id, related_item_id)
);

CREATE INDEX IF NOT EXISTS idx_koi_item_related_item_item ON koi_item_related_item (item_id);
CREATE INDEX IF NOT EXISTS idx_koi_item_related_item_related ON koi_item_related_item (related_item_id);

-- 14. koi_wishlist
CREATE TABLE IF NOT EXISTS koi_wishlist (
    id CHAR(36) NOT NULL,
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
    created_at TIMESTAMP(0) WITHOUT TIME ZONE NOT NULL,
    updated_at TIMESTAMP(0) WITHOUT TIME ZONE DEFAULT NULL,
    PRIMARY KEY (id)
);

CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_wishlist_image ON koi_wishlist (image);
CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_wishlist_children_dc ON koi_wishlist (children_display_configuration_id);
CREATE INDEX IF NOT EXISTS idx_koi_wishlist_owner ON koi_wishlist (owner_id);
CREATE INDEX IF NOT EXISTS idx_koi_wishlist_parent ON koi_wishlist (parent_id);
CREATE INDEX IF NOT EXISTS idx_wishlist_final_visibility ON koi_wishlist (final_visibility);

-- 15. koi_wish
CREATE TABLE IF NOT EXISTS koi_wish (
    id CHAR(36) NOT NULL,
    wishlist_id CHAR(36) DEFAULT NULL,
    owner_id CHAR(36) DEFAULT NULL,
    name VARCHAR(255) NOT NULL,
    url TEXT DEFAULT NULL,
    price VARCHAR(255) DEFAULT NULL,
    currency VARCHAR(6) DEFAULT NULL,
    comment TEXT DEFAULT NULL,
    image VARCHAR(255) DEFAULT NULL,
    image_small_thumbnail VARCHAR(255) DEFAULT NULL,
    visibility VARCHAR(10) NOT NULL,
    parent_visibility VARCHAR(10) DEFAULT NULL,
    final_visibility VARCHAR(10) NOT NULL,
    scraped_from_url TEXT DEFAULT NULL,
    position INT NOT NULL,
    created_at TIMESTAMP(0) WITHOUT TIME ZONE NOT NULL,
    updated_at TIMESTAMP(0) WITHOUT TIME ZONE DEFAULT NULL,
    PRIMARY KEY (id)
);

CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_wish_image ON koi_wish (image);
CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_wish_image_small ON koi_wish (image_small_thumbnail);
CREATE INDEX IF NOT EXISTS idx_koi_wish_wishlist ON koi_wish (wishlist_id);
CREATE INDEX IF NOT EXISTS idx_koi_wish_owner ON koi_wish (owner_id);
CREATE INDEX IF NOT EXISTS idx_wish_final_visibility ON koi_wish (final_visibility);

-- 16. koi_album
CREATE TABLE IF NOT EXISTS koi_album (
    id CHAR(36) NOT NULL,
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
    created_at TIMESTAMP(0) WITHOUT TIME ZONE NOT NULL,
    updated_at TIMESTAMP(0) WITHOUT TIME ZONE DEFAULT NULL,
    PRIMARY KEY (id)
);

CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_album_image ON koi_album (image);
CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_album_children_dc ON koi_album (children_display_configuration_id);
CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_album_photos_dc ON koi_album (photos_display_configuration_id);
CREATE INDEX IF NOT EXISTS idx_koi_album_owner ON koi_album (owner_id);
CREATE INDEX IF NOT EXISTS idx_koi_album_parent ON koi_album (parent_id);
CREATE INDEX IF NOT EXISTS idx_album_final_visibility ON koi_album (final_visibility);

-- 17. koi_photo
CREATE TABLE IF NOT EXISTS koi_photo (
    id CHAR(36) NOT NULL,
    album_id CHAR(36) DEFAULT NULL,
    owner_id CHAR(36) DEFAULT NULL,
    title VARCHAR(255) NOT NULL,
    comment TEXT DEFAULT NULL,
    place VARCHAR(255) DEFAULT NULL,
    image VARCHAR(255) DEFAULT NULL,
    image_small_thumbnail VARCHAR(255) DEFAULT NULL,
    taken_at TIMESTAMP(0) WITHOUT TIME ZONE DEFAULT NULL,
    visibility VARCHAR(10) NOT NULL,
    parent_visibility VARCHAR(10) DEFAULT NULL,
    final_visibility VARCHAR(10) NOT NULL,
    created_at TIMESTAMP(0) WITHOUT TIME ZONE NOT NULL,
    updated_at TIMESTAMP(0) WITHOUT TIME ZONE DEFAULT NULL,
    PRIMARY KEY (id)
);

CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_photo_image ON koi_photo (image);
CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_photo_image_small ON koi_photo (image_small_thumbnail);
CREATE INDEX IF NOT EXISTS idx_koi_photo_album ON koi_photo (album_id);
CREATE INDEX IF NOT EXISTS idx_koi_photo_owner ON koi_photo (owner_id);
CREATE INDEX IF NOT EXISTS idx_photo_final_visibility ON koi_photo (final_visibility);

-- 18. koi_loan
CREATE TABLE IF NOT EXISTS koi_loan (
    id CHAR(36) NOT NULL,
    item_id CHAR(36) DEFAULT NULL,
    owner_id CHAR(36) DEFAULT NULL,
    lent_to VARCHAR(255) NOT NULL,
    lent_at TIMESTAMP(0) WITHOUT TIME ZONE NOT NULL,
    returned_at TIMESTAMP(0) WITHOUT TIME ZONE DEFAULT NULL,
    PRIMARY KEY (id)
);

CREATE INDEX IF NOT EXISTS idx_koi_loan_item ON koi_loan (item_id);
CREATE INDEX IF NOT EXISTS idx_koi_loan_owner ON koi_loan (owner_id);

-- 19. koi_inventory
CREATE TABLE IF NOT EXISTS koi_inventory (
    id CHAR(36) NOT NULL,
    owner_id CHAR(36) DEFAULT NULL,
    name VARCHAR(255) NOT NULL,
    content JSON NOT NULL,
    created_at TIMESTAMP(0) WITHOUT TIME ZONE NOT NULL,
    updated_at TIMESTAMP(0) WITHOUT TIME ZONE DEFAULT NULL,
    PRIMARY KEY (id)
);

CREATE INDEX IF NOT EXISTS idx_koi_inventory_owner ON koi_inventory (owner_id);

-- 20. koi_log
CREATE TABLE IF NOT EXISTS koi_log (
    id CHAR(36) NOT NULL,
    owner_id CHAR(36) DEFAULT NULL,
    type VARCHAR(6) DEFAULT NULL,
    logged_at TIMESTAMP(0) WITHOUT TIME ZONE NOT NULL,
    object_id VARCHAR(36) NOT NULL,
    object_label VARCHAR(255) NOT NULL,
    object_class VARCHAR(255) NOT NULL,
    object_deleted BOOLEAN DEFAULT FALSE NOT NULL,
    PRIMARY KEY (id)
);

CREATE INDEX IF NOT EXISTS idx_koi_log_owner ON koi_log (owner_id);

-- 21. koi_scraper
CREATE TABLE IF NOT EXISTS koi_scraper (
    id CHAR(36) NOT NULL,
    owner_id CHAR(36) DEFAULT NULL,
    name VARCHAR(255) NOT NULL,
    type VARCHAR(15) NOT NULL,
    url_pattern TEXT DEFAULT NULL,
    content_type VARCHAR(15) NOT NULL,
    name_path TEXT DEFAULT NULL,
    image_path TEXT DEFAULT NULL,
    price_path TEXT DEFAULT NULL,
    headers JSON DEFAULT NULL,
    created_at TIMESTAMP(0) WITHOUT TIME ZONE NOT NULL,
    updated_at TIMESTAMP(0) WITHOUT TIME ZONE DEFAULT NULL,
    PRIMARY KEY (id)
);

CREATE INDEX IF NOT EXISTS idx_koi_scraper_owner ON koi_scraper (owner_id);

-- 22. koi_path
CREATE TABLE IF NOT EXISTS koi_path (
    id CHAR(36) NOT NULL,
    scraper_id CHAR(36) DEFAULT NULL,
    owner_id CHAR(36) DEFAULT NULL,
    name VARCHAR(255) NOT NULL,
    type VARCHAR(15) NOT NULL,
    path TEXT NOT NULL,
    position INT NOT NULL,
    PRIMARY KEY (id)
);

CREATE INDEX IF NOT EXISTS idx_koi_path_scraper ON koi_path (scraper_id);
CREATE INDEX IF NOT EXISTS idx_koi_path_owner ON koi_path (owner_id);

-- 23. koi_search
CREATE TABLE IF NOT EXISTS koi_search (
    id CHAR(36) NOT NULL,
    display_configuration_id CHAR(36) DEFAULT NULL,
    owner_id CHAR(36) DEFAULT NULL,
    name VARCHAR(255) DEFAULT NULL,
    number_of_results BIGINT DEFAULT NULL,
    PRIMARY KEY (id)
);

CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_search_dc ON koi_search (display_configuration_id);
CREATE INDEX IF NOT EXISTS idx_koi_search_owner ON koi_search (owner_id);

-- 24. koi_search_block
CREATE TABLE IF NOT EXISTS koi_search_block (
    id CHAR(36) NOT NULL,
    search_id CHAR(36) DEFAULT NULL,
    "condition" VARCHAR(255) DEFAULT NULL,
    PRIMARY KEY (id)
);

CREATE INDEX IF NOT EXISTS idx_koi_search_block_search ON koi_search_block (search_id);

-- 25. koi_search_filter
CREATE TABLE IF NOT EXISTS koi_search_filter (
    id CHAR(36) NOT NULL,
    block_id CHAR(36) DEFAULT NULL,
    "condition" VARCHAR(255) DEFAULT NULL,
    type VARCHAR(255) NOT NULL,
    datum_label VARCHAR(255) DEFAULT NULL,
    datum_type VARCHAR(255) DEFAULT NULL,
    operator VARCHAR(255) NOT NULL,
    value VARCHAR(255) DEFAULT NULL,
    PRIMARY KEY (id)
);

CREATE INDEX IF NOT EXISTS idx_koi_search_filter_block ON koi_search_filter (block_id);

-- 26. koi_import
CREATE TABLE IF NOT EXISTS koi_import (
    id CHAR(36) NOT NULL,
    collection_id CHAR(36) DEFAULT NULL,
    owner_id CHAR(36) DEFAULT NULL,
    filename VARCHAR(255) NOT NULL,
    status VARCHAR(255) NOT NULL,
    total_rows INT NOT NULL,
    processed_rows INT NOT NULL,
    imported_items INT NOT NULL,
    errors JSON NOT NULL,
    created_at TIMESTAMP(0) WITHOUT TIME ZONE NOT NULL,
    finished_at TIMESTAMP(0) WITHOUT TIME ZONE DEFAULT NULL,
    PRIMARY KEY (id)
);

CREATE INDEX IF NOT EXISTS idx_koi_import_collection ON koi_import (collection_id);
CREATE INDEX IF NOT EXISTS idx_koi_import_owner ON koi_import (owner_id);

-- 27. koi_error
CREATE TABLE IF NOT EXISTS koi_error (
    id CHAR(36) NOT NULL,
    message TEXT NOT NULL,
    level SMALLINT NOT NULL,
    level_name VARCHAR(255) NOT NULL,
    trace JSON NOT NULL,
    count INT NOT NULL,
    last_occurrence_at TIMESTAMP(0) WITHOUT TIME ZONE NOT NULL,
    created_at TIMESTAMP(0) WITHOUT TIME ZONE NOT NULL,
    PRIMARY KEY (id)
);

-- Idempotent foreign key creation (checks by table + column so existing Doctrine-named FKs are never duplicated)
DO $$
DECLARE
    fk RECORD;
BEGIN
    FOR fk IN
        SELECT * FROM (VALUES
            ('koi_user', 'collections_display_configuration_id', 'fk_koi_user_collections_dc', 'koi_display_configuration', 'id', ''),
            ('koi_user', 'wishlists_display_configuration_id', 'fk_koi_user_wishlists_dc', 'koi_display_configuration', 'id', ''),
            ('koi_user', 'albums_display_configuration_id', 'fk_koi_user_albums_dc', 'koi_display_configuration', 'id', ''),
            ('koi_display_configuration', 'owner_id', 'fk_koi_display_configuration_owner', 'koi_user', 'id', ''),
            ('koi_choice_list', 'owner_id', 'fk_koi_choice_list_owner', 'koi_user', 'id', ''),
            ('koi_template', 'owner_id', 'fk_koi_template_owner', 'koi_user', 'id', ''),
            ('koi_field', 'choice_list_id', 'fk_koi_field_choice_list', 'koi_choice_list', 'id', ''),
            ('koi_field', 'template_id', 'fk_koi_field_template', 'koi_template', 'id', ''),
            ('koi_field', 'owner_id', 'fk_koi_field_owner', 'koi_user', 'id', ''),
            ('koi_collection', 'children_display_configuration_id', 'fk_koi_collection_children_dc', 'koi_display_configuration', 'id', ''),
            ('koi_collection', 'parent_id', 'fk_koi_collection_parent', 'koi_collection', 'id', ''),
            ('koi_collection', 'owner_id', 'fk_koi_collection_owner', 'koi_user', 'id', ''),
            ('koi_collection', 'items_display_configuration_id', 'fk_koi_collection_items_dc', 'koi_display_configuration', 'id', ''),
            ('koi_collection', 'items_default_template_id', 'fk_koi_collection_default_template', 'koi_template', 'id', 'ON DELETE SET NULL'),
            ('koi_item', 'collection_id', 'fk_koi_item_collection', 'koi_collection', 'id', ''),
            ('koi_item', 'owner_id', 'fk_koi_item_owner', 'koi_user', 'id', ''),
            ('koi_datum', 'item_id', 'fk_koi_datum_item', 'koi_item', 'id', ''),
            ('koi_datum', 'collection_id', 'fk_koi_datum_collection', 'koi_collection', 'id', ''),
            ('koi_datum', 'choice_list_id', 'fk_koi_datum_choice_list', 'koi_choice_list', 'id', ''),
            ('koi_datum', 'owner_id', 'fk_koi_datum_owner', 'koi_user', 'id', ''),
            ('koi_tag_category', 'owner_id', 'fk_koi_tag_category_owner', 'koi_user', 'id', ''),
            ('koi_tag', 'owner_id', 'fk_koi_tag_owner', 'koi_user', 'id', ''),
            ('koi_tag', 'category_id', 'fk_koi_tag_category', 'koi_tag_category', 'id', 'ON DELETE SET NULL'),
            ('koi_tag', 'items_display_configuration_id', 'fk_koi_tag_items_dc', 'koi_display_configuration', 'id', ''),
            ('koi_item_tag', 'item_id', 'fk_koi_item_tag_item', 'koi_item', 'id', 'ON DELETE CASCADE'),
            ('koi_item_tag', 'tag_id', 'fk_koi_item_tag_tag', 'koi_tag', 'id', 'ON DELETE CASCADE'),
            ('koi_item_related_item', 'item_id', 'fk_koi_item_related_item_item', 'koi_item', 'id', 'ON DELETE CASCADE'),
            ('koi_item_related_item', 'related_item_id', 'fk_koi_item_related_item_related', 'koi_item', 'id', 'ON DELETE CASCADE'),
            ('koi_wishlist', 'owner_id', 'fk_koi_wishlist_owner', 'koi_user', 'id', ''),
            ('koi_wishlist', 'parent_id', 'fk_koi_wishlist_parent', 'koi_wishlist', 'id', ''),
            ('koi_wishlist', 'children_display_configuration_id', 'fk_koi_wishlist_children_dc', 'koi_display_configuration', 'id', ''),
            ('koi_wish', 'wishlist_id', 'fk_koi_wish_wishlist', 'koi_wishlist', 'id', ''),
            ('koi_wish', 'owner_id', 'fk_koi_wish_owner', 'koi_user', 'id', ''),
            ('koi_album', 'owner_id', 'fk_koi_album_owner', 'koi_user', 'id', ''),
            ('koi_album', 'parent_id', 'fk_koi_album_parent', 'koi_album', 'id', ''),
            ('koi_album', 'children_display_configuration_id', 'fk_koi_album_children_dc', 'koi_display_configuration', 'id', ''),
            ('koi_album', 'photos_display_configuration_id', 'fk_koi_album_photos_dc', 'koi_display_configuration', 'id', ''),
            ('koi_photo', 'album_id', 'fk_koi_photo_album', 'koi_album', 'id', ''),
            ('koi_photo', 'owner_id', 'fk_koi_photo_owner', 'koi_user', 'id', ''),
            ('koi_loan', 'item_id', 'fk_koi_loan_item', 'koi_item', 'id', ''),
            ('koi_loan', 'owner_id', 'fk_koi_loan_owner', 'koi_user', 'id', ''),
            ('koi_inventory', 'owner_id', 'fk_koi_inventory_owner', 'koi_user', 'id', ''),
            ('koi_log', 'owner_id', 'fk_koi_log_owner', 'koi_user', 'id', ''),
            ('koi_scraper', 'owner_id', 'fk_koi_scraper_owner', 'koi_user', 'id', ''),
            ('koi_path', 'scraper_id', 'fk_koi_path_scraper', 'koi_scraper', 'id', ''),
            ('koi_path', 'owner_id', 'fk_koi_path_owner', 'koi_user', 'id', ''),
            ('koi_search', 'display_configuration_id', 'fk_koi_search_dc', 'koi_display_configuration', 'id', ''),
            ('koi_search', 'owner_id', 'fk_koi_search_owner', 'koi_user', 'id', ''),
            ('koi_search_block', 'search_id', 'fk_koi_search_block_search', 'koi_search', 'id', ''),
            ('koi_search_filter', 'block_id', 'fk_koi_search_filter_block', 'koi_search_block', 'id', ''),
            ('koi_import', 'collection_id', 'fk_koi_import_collection', 'koi_collection', 'id', ''),
            ('koi_import', 'owner_id', 'fk_koi_import_owner', 'koi_user', 'id', '')
        ) AS t(tbl, col, cname, ref_tbl, ref_col, on_del)
    LOOP
        IF NOT EXISTS (
            SELECT 1
            FROM pg_constraint c
            JOIN pg_attribute a ON a.attrelid = c.conrelid AND a.attnum = ANY(c.conkey)
            WHERE c.contype = 'f'
              AND c.conrelid = fk.tbl::regclass
              AND a.attname = fk.col
        ) THEN
            EXECUTE format(
                'ALTER TABLE %I ADD CONSTRAINT %I FOREIGN KEY (%I) REFERENCES %I (%I) %s NOT DEFERRABLE INITIALLY IMMEDIATE',
                fk.tbl, fk.cname, fk.col, fk.ref_tbl, fk.ref_col, fk.on_del
            );
        END IF;
    END LOOP;
END $$;

-- Seed the 8 default koi_configuration rows idempotently
INSERT INTO koi_configuration (id, label, value, created_at) VALUES
    ('01900000-0000-7000-8000-000000000001', 'thumbnails-format', NULL, NOW()),
    ('01900000-0000-7000-8000-000000000002', 'custom-light-theme-css', NULL, NOW()),
    ('01900000-0000-7000-8000-000000000003', 'custom-dark-theme-css', NULL, NOW()),
    ('01900000-0000-7000-8000-000000000004', 'enable-metrics', NULL, NOW()),
    ('01900000-0000-7000-8000-000000000005', 'app-name', NULL, NOW()),
    ('01900000-0000-7000-8000-000000000006', 'app-logo', NULL, NOW()),
    ('01900000-0000-7000-8000-000000000007', 'enable-scraping', '1', NOW()),
    ('01900000-0000-7000-8000-000000000008', 'enable-import', '1', NOW())
ON CONFLICT (label) DO NOTHING;
