CREATE TABLE user_curation_preferences (
    user_id UUID PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    region TEXT NOT NULL DEFAULT 'US'
        CHECK (region ~ '^[A-Z]{2}$'),
    default_playlist_size INTEGER NOT NULL DEFAULT 50
        CHECK (default_playlist_size BETWEEN 15 AND 100),
    discovery_ratio DOUBLE PRECISION NOT NULL DEFAULT 0.60
        CHECK (discovery_ratio >= 0.0 AND discovery_ratio <= 1.0),
    obscurity_level DOUBLE PRECISION NOT NULL DEFAULT 0.50
        CHECK (obscurity_level >= 0.0 AND obscurity_level <= 1.0),
    rotating_mix_slots INTEGER NOT NULL DEFAULT 4
        CHECK (rotating_mix_slots BETWEEN 0 AND 8),
    taste_notes TEXT
        CHECK (taste_notes IS NULL OR char_length(taste_notes) <= 1000),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP
);
