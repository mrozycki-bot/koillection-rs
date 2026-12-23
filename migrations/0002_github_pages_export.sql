-- Per-user GitHub Pages automated static export configuration
CREATE TABLE IF NOT EXISTS koi_github_pages_config (
    id CHAR(36) NOT NULL,
    owner_id CHAR(36) NOT NULL,
    enabled BOOLEAN DEFAULT FALSE NOT NULL,
    repo_url TEXT DEFAULT '' NOT NULL,
    branch VARCHAR(255) DEFAULT 'gh-pages' NOT NULL,
    target_subdir VARCHAR(255) DEFAULT '' NOT NULL,
    auth_method VARCHAR(20) DEFAULT 'pat' NOT NULL,
    pat_token TEXT DEFAULT NULL,
    ssh_private_key TEXT DEFAULT NULL,
    ssh_public_key TEXT DEFAULT NULL,
    site_title VARCHAR(255) DEFAULT '' NOT NULL,
    custom_domain VARCHAR(255) DEFAULT NULL,
    selected_collection_ids JSON DEFAULT '[]' NOT NULL,
    selected_wishlist_ids JSON DEFAULT '[]' NOT NULL,
    selected_album_ids JSON DEFAULT '[]' NOT NULL,
    respect_public_visibility_only BOOLEAN DEFAULT FALSE NOT NULL,
    image_mode VARCHAR(20) DEFAULT 'full' NOT NULL,
    interactive_js BOOLEAN DEFAULT TRUE NOT NULL,
    debounce_seconds INT DEFAULT 30 NOT NULL,
    last_export_status VARCHAR(20) DEFAULT NULL,
    last_export_at TIMESTAMP(0) WITHOUT TIME ZONE DEFAULT NULL,
    last_export_commit VARCHAR(64) DEFAULT NULL,
    last_export_error TEXT DEFAULT NULL,
    last_export_stats JSON DEFAULT NULL,
    created_at TIMESTAMP(0) WITHOUT TIME ZONE NOT NULL,
    updated_at TIMESTAMP(0) WITHOUT TIME ZONE DEFAULT NULL,
    PRIMARY KEY (id)
);

CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_github_pages_config_owner ON koi_github_pages_config (owner_id);

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1
        FROM pg_constraint c
        JOIN pg_attribute a ON a.attrelid = c.conrelid AND a.attnum = ANY(c.conkey)
        WHERE c.contype = 'f'
          AND c.conrelid = 'koi_github_pages_config'::regclass
          AND a.attname = 'owner_id'
    ) THEN
        ALTER TABLE koi_github_pages_config
            ADD CONSTRAINT fk_koi_github_pages_config_owner
            FOREIGN KEY (owner_id) REFERENCES koi_user (id) ON DELETE CASCADE NOT DEFERRABLE INITIALLY IMMEDIATE;
    END IF;
END $$;
