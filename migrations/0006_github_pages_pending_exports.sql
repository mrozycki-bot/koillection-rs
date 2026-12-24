-- Exports that wait or run, so that a restart of the server does not lose them. Every change of
-- the content and every manual request stores a new random value. An export removes the values that
-- it found when it started, so those stored since then stay.
ALTER TABLE koi_github_pages_config
    ADD COLUMN IF NOT EXISTS pending_change CHAR(36) DEFAULT NULL,
    ADD COLUMN IF NOT EXISTS pending_manual_export CHAR(36) DEFAULT NULL;

-- Whether the export was already started again after a stop of the server. It is not started a
-- third time, because it may be the reason why the server stops.
ALTER TABLE koi_github_pages_config
    ADD COLUMN IF NOT EXISTS pending_retried BOOLEAN DEFAULT FALSE NOT NULL;
