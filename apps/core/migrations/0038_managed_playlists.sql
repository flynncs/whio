CREATE EXTENSION IF NOT EXISTS pg_trgm;

CREATE TABLE managed_playlists (
    playlist_id UUID PRIMARY KEY REFERENCES playlists (id) ON DELETE CASCADE,
    owner_id UUID NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    template_key TEXT NOT NULL CHECK (char_length(template_key) BETWEEN 1 AND 200),
    kind TEXT NOT NULL CHECK (
        kind IN (
            'editorial_chart',
            'editorial_mood',
            'algotorial',
            'daily_mix',
            'daylist',
            'discover_weekly',
            'on_repeat',
            'prompt'
        )
    ),
    naming_group TEXT CHECK (naming_group IS NULL OR char_length(naming_group) BETWEEN 1 AND 100),
    tags TEXT[] NOT NULL DEFAULT '{}',
    source_spec JSONB NOT NULL DEFAULT '{}'::jsonb,
    refresh_cadence_seconds BIGINT NOT NULL CHECK (refresh_cadence_seconds > 0),
    next_refresh_at TIMESTAMPTZ NOT NULL,
    last_refreshed_at TIMESTAMPTZ,
    readonly BOOLEAN NOT NULL DEFAULT TRUE,
    artwork_source_url TEXT CHECK (
        artwork_source_url IS NULL OR char_length(artwork_source_url) BETWEEN 1 AND 2048
    ),
    artwork_revision BIGINT NOT NULL DEFAULT 0 CHECK (artwork_revision >= 0),
    enabled BOOLEAN NOT NULL DEFAULT TRUE,
    last_error TEXT CHECK (last_error IS NULL OR char_length(last_error) <= 2000),
    UNIQUE (owner_id, template_key)
);

CREATE INDEX managed_playlists_due_idx
    ON managed_playlists (next_refresh_at)
    WHERE enabled;

CREATE INDEX managed_playlists_tags_gin_idx
    ON managed_playlists USING GIN (tags);

CREATE INDEX playlists_name_trgm_idx
    ON playlists USING GIN (lower(name) gin_trgm_ops);

CREATE INDEX playlists_comment_trgm_idx
    ON playlists USING GIN (lower(COALESCE(comment, '')) gin_trgm_ops);

CREATE TABLE playlist_refresh_runs (
    id UUID PRIMARY KEY,
    playlist_id UUID NOT NULL REFERENCES managed_playlists (playlist_id) ON DELETE CASCADE,
    started_at TIMESTAMPTZ NOT NULL DEFAULT CURRENT_TIMESTAMP,
    finished_at TIMESTAMPTZ,
    status TEXT NOT NULL CHECK (status IN ('running', 'succeeded', 'degraded_fallback', 'failed')),
    strategy TEXT NOT NULL CHECK (
        strategy IN ('ytm_editorial', 'algotorial_deterministic', 'llm_curated', 'sql_stats')
    ),
    tracks_written INTEGER CHECK (tracks_written IS NULL OR tracks_written >= 0),
    tracks_retained INTEGER CHECK (tracks_retained IS NULL OR tracks_retained >= 0),
    llm_model TEXT CHECK (llm_model IS NULL OR char_length(llm_model) BETWEEN 1 AND 200),
    llm_tokens_in INTEGER CHECK (llm_tokens_in IS NULL OR llm_tokens_in >= 0),
    llm_tokens_out INTEGER CHECK (llm_tokens_out IS NULL OR llm_tokens_out >= 0),
    tool_calls_count INTEGER CHECK (tool_calls_count IS NULL OR tool_calls_count >= 0),
    summary_json JSONB,
    error_message TEXT CHECK (error_message IS NULL OR char_length(error_message) <= 2000)
);

CREATE INDEX playlist_refresh_runs_playlist_started_idx
    ON playlist_refresh_runs (playlist_id, started_at DESC);
