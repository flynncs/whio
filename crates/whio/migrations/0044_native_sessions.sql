-- Native sign-in: provider identities linked to users (the table has existed
-- since 0002, unused), and server-side web sessions. Facade accounts never
-- open these.

ALTER TABLE oidc_identities
    ADD COLUMN id UUID NOT NULL DEFAULT gen_random_uuid(),
    ADD COLUMN last_login_at TIMESTAMPTZ,
    ADD CONSTRAINT oidc_identities_pkey PRIMARY KEY (id);

CREATE INDEX oidc_identities_user_id_idx ON oidc_identities (user_id);

-- The session token itself is never stored: only its SHA-256 digest.
CREATE TABLE web_sessions (
    id UUID PRIMARY KEY,
    token_digest BYTEA NOT NULL UNIQUE,
    user_id UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    identity_id UUID REFERENCES oidc_identities (id) ON DELETE CASCADE,
    created_at TIMESTAMPTZ NOT NULL,
    last_seen_at TIMESTAMPTZ NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    revoked_at TIMESTAMPTZ
);

CREATE INDEX web_sessions_user_id_idx ON web_sessions (user_id);
CREATE INDEX web_sessions_expires_at_idx ON web_sessions (expires_at);
