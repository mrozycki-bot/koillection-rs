-- New GitHub Pages export configurations leave non-public content out by default.
-- Existing rows keep the choice they already store.
ALTER TABLE koi_github_pages_config
    ALTER COLUMN respect_public_visibility_only SET DEFAULT TRUE;

-- Non-public elements the owner has explicitly agreed to publish, as a JSON array of
-- {"kind", "id", "visibility"}. Empty for existing rows, so they must confirm before the next
-- export that contains non-public content.
ALTER TABLE koi_github_pages_config
    ADD COLUMN IF NOT EXISTS confirmed_non_public JSONB DEFAULT '[]' NOT NULL;
