-- facade accounts: per-app logins owned by a native user and bound to exactly
-- one compatibility facade. their credentials open that facade and nothing
-- else; native routes never accept them.
CREATE TABLE facade_accounts (
    id UUID PRIMARY KEY,
    user_id UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    facade TEXT NOT NULL CHECK (facade IN ('subsonic', 'navidrome')),
    username TEXT NOT NULL CHECK (char_length(username) BETWEEN 1 AND 100),
    label TEXT NOT NULL CHECK (char_length(label) BETWEEN 1 AND 200),
    migrated BOOLEAN NOT NULL DEFAULT FALSE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    last_used_at TIMESTAMPTZ,
    revoked_at TIMESTAMPTZ
);

CREATE UNIQUE INDEX facade_accounts_login_idx
    ON facade_accounts (facade, lower(username))
    WHERE revoked_at IS NULL;
CREATE INDEX facade_accounts_user_idx ON facade_accounts (user_id);

-- salted-md5 forces recoverable secrets, so these rows are decryptable by
-- design. `secret_context` is the associated data the secret was sealed with:
-- the row's own id for new rows, the original row id for migrated copies.
CREATE TABLE facade_app_passwords (
    id UUID PRIMARY KEY,
    facade_account_id UUID NOT NULL REFERENCES facade_accounts (id) ON DELETE CASCADE,
    label TEXT NOT NULL CHECK (char_length(label) BETWEEN 1 AND 200),
    encrypted_secret BYTEA NOT NULL,
    secret_context UUID NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    last_used_at TIMESTAMPTZ,
    revoked_at TIMESTAMPTZ
);

CREATE INDEX facade_app_passwords_account_idx ON facade_app_passwords (facade_account_id);

-- one-way credentials only; recoverable secret material may never live here
CREATE TABLE facade_api_keys (
    id UUID PRIMARY KEY,
    facade_account_id UUID NOT NULL REFERENCES facade_accounts (id) ON DELETE CASCADE,
    label TEXT NOT NULL CHECK (char_length(label) BETWEEN 1 AND 200),
    lookup_digest BYTEA NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    last_used_at TIMESTAMPTZ,
    revoked_at TIMESTAMPTZ
);

CREATE UNIQUE INDEX facade_api_keys_lookup_digest_idx ON facade_api_keys (lookup_digest);

-- every user that held a credential gets one migrated account per facade,
-- named after the native user, so existing clients keep signing in unchanged
INSERT INTO facade_accounts (id, user_id, facade, username, label, migrated)
SELECT gen_random_uuid(), u.id, f.facade, u.username, 'migrated', TRUE
FROM users u
CROSS JOIN (VALUES ('subsonic'), ('navidrome')) AS f (facade)
WHERE EXISTS (SELECT 1 FROM subsonic_app_passwords p WHERE p.user_id = u.id)
   OR (f.facade = 'subsonic'
       AND EXISTS (SELECT 1 FROM api_credentials k WHERE k.user_id = u.id));

-- navidrome copies keep the original ids, so outstanding navidrome session
-- tokens (which name the credential id) stay valid
INSERT INTO facade_app_passwords
    (id, facade_account_id, label, encrypted_secret, secret_context,
     created_at, last_used_at, revoked_at)
SELECT p.id, a.id, p.label, p.encrypted_secret, p.id,
       p.created_at, p.last_used_at, p.revoked_at
FROM subsonic_app_passwords p
JOIN facade_accounts a
  ON a.user_id = p.user_id AND a.facade = 'navidrome' AND a.migrated;

INSERT INTO facade_app_passwords
    (id, facade_account_id, label, encrypted_secret, secret_context,
     created_at, last_used_at, revoked_at)
SELECT gen_random_uuid(), a.id, p.label, p.encrypted_secret, p.id,
       p.created_at, p.last_used_at, p.revoked_at
FROM subsonic_app_passwords p
JOIN facade_accounts a
  ON a.user_id = p.user_id AND a.facade = 'subsonic' AND a.migrated;

-- api keys are an OpenSubsonic mechanism; they move to the subsonic account
INSERT INTO facade_api_keys
    (id, facade_account_id, label, lookup_digest, created_at, last_used_at, revoked_at)
SELECT k.id, a.id, k.label, k.lookup_digest, k.created_at, k.last_used_at, k.revoked_at
FROM api_credentials k
JOIN facade_accounts a
  ON a.user_id = k.user_id AND a.facade = 'subsonic' AND a.migrated;

DROP TABLE subsonic_app_passwords;
DROP TABLE api_credentials;
