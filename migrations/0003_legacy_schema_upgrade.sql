-- Idempotent schema upgrade for pre-v1.9.1 Koillection PostgreSQL databases
-- (upgrades databases from Version20250824174425+ up to v1.9.1 parity).

ALTER TABLE koi_scraper ADD COLUMN IF NOT EXISTS content_type VARCHAR(15) NOT NULL DEFAULT 'html';
ALTER TABLE koi_wish ADD COLUMN IF NOT EXISTS position INT NOT NULL DEFAULT 0;
ALTER TABLE koi_item ADD COLUMN IF NOT EXISTS description TEXT DEFAULT NULL;
ALTER TABLE koi_user ADD COLUMN IF NOT EXISTS first_day_of_week SMALLINT NOT NULL DEFAULT 1;
ALTER TABLE koi_user ADD COLUMN IF NOT EXISTS import_feature_enabled BOOLEAN NOT NULL DEFAULT true;

ALTER TABLE koi_album ADD COLUMN IF NOT EXISTS normalized_title VARCHAR(255) DEFAULT NULL;
ALTER TABLE koi_collection ADD COLUMN IF NOT EXISTS normalized_title VARCHAR(255) DEFAULT NULL;
ALTER TABLE koi_datum ADD COLUMN IF NOT EXISTS normalized_value TEXT DEFAULT NULL;
ALTER TABLE koi_item ADD COLUMN IF NOT EXISTS normalized_name VARCHAR(255) DEFAULT NULL;
ALTER TABLE koi_tag ADD COLUMN IF NOT EXISTS normalized_label VARCHAR(255) DEFAULT NULL;
ALTER TABLE koi_wishlist ADD COLUMN IF NOT EXISTS normalized_name VARCHAR(255) DEFAULT NULL;

UPDATE koi_album SET normalized_title = LOWER(title) WHERE normalized_title IS NULL AND title IS NOT NULL;
UPDATE koi_collection SET normalized_title = LOWER(title) WHERE normalized_title IS NULL AND title IS NOT NULL;
UPDATE koi_datum SET normalized_value = LOWER(value) WHERE normalized_value IS NULL AND value IS NOT NULL;
UPDATE koi_item SET normalized_name = LOWER(name) WHERE normalized_name IS NULL AND name IS NOT NULL;
UPDATE koi_tag SET normalized_label = LOWER(label) WHERE normalized_label IS NULL AND label IS NOT NULL;
UPDATE koi_wishlist SET normalized_name = LOWER(name) WHERE normalized_name IS NULL AND name IS NOT NULL;
