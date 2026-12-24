-- The export leaves out files that are larger than this. GitHub refuses files over 100 MiB.
ALTER TABLE koi_github_pages_config
    ADD COLUMN IF NOT EXISTS max_file_size_mib INTEGER DEFAULT 100 NOT NULL;
