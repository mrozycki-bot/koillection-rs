-- Changes to existing data that the server makes itself, because SQL cannot make them. A row is
-- added when such a change is complete, so it runs once, and again after an interruption.
CREATE TABLE IF NOT EXISTS koi_data_upgrade (
    name VARCHAR(100) NOT NULL,
    completed_at TIMESTAMP(0) WITHOUT TIME ZONE NOT NULL,
    PRIMARY KEY (name)
);
