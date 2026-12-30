-- Accounts of an OpenID Connect provider through which users can sign in. A table of its own, so
-- that koi_user stays as Legacy PHP knows it.
CREATE TABLE IF NOT EXISTS koi_user_identity (
    id CHAR(36) NOT NULL,
    user_id CHAR(36) NOT NULL,
    issuer TEXT NOT NULL,
    subject TEXT NOT NULL,
    created_at TIMESTAMP(0) WITHOUT TIME ZONE NOT NULL,
    PRIMARY KEY (id),
    CONSTRAINT fk_koi_user_identity_user FOREIGN KEY (user_id) REFERENCES koi_user (id) ON DELETE CASCADE
);

CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_user_identity_subject ON koi_user_identity (issuer, subject);
CREATE UNIQUE INDEX IF NOT EXISTS uniq_koi_user_identity_user ON koi_user_identity (user_id, issuer);
