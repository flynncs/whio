ALTER TABLE users
    ADD COLUMN IF NOT EXISTS timezone TEXT NOT NULL DEFAULT 'UTC'
        CHECK (char_length(timezone) BETWEEN 1 AND 100);

CREATE TABLE user_taste_profiles (
    user_id UUID PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    computed_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    short_term_json JSONB NOT NULL DEFAULT '{}'::jsonb,
    long_term_json JSONB NOT NULL DEFAULT '{}'::jsonb,
    time_buckets_json JSONB NOT NULL DEFAULT '{}'::jsonb,
    clusters_json JSONB NOT NULL DEFAULT '[]'::jsonb,
    cooldown_track_ids UUID[] NOT NULL DEFAULT '{}',
    suppressed_track_ids UUID[] NOT NULL DEFAULT '{}',
    source_stats_json JSONB NOT NULL DEFAULT '{}'::jsonb
);

CREATE INDEX user_taste_profiles_computed_at_idx
    ON user_taste_profiles (computed_at);
