-- completed, repaired remote media kept on disk so replays skip the provider.
CREATE TABLE playback_cache_entries (
    provider_id      TEXT        NOT NULL CHECK (char_length(provider_id) BETWEEN 1 AND 64),
    external_id      TEXT        NOT NULL CHECK (char_length(external_id) BETWEEN 1 AND 512),
    relative_path    TEXT        NOT NULL CHECK (char_length(relative_path) BETWEEN 1 AND 1024),
    size_bytes       BIGINT      NOT NULL CHECK (size_bytes > 0),
    content_type     TEXT        NOT NULL CHECK (char_length(content_type) BETWEEN 1 AND 100),
    container        TEXT        NOT NULL CHECK (char_length(container) BETWEEN 1 AND 40),
    codec            TEXT        NOT NULL CHECK (char_length(codec) BETWEEN 1 AND 40),
    bitrate_kbps     INTEGER     CHECK (bitrate_kbps IS NULL OR bitrate_kbps > 0),
    sample_rate_hz   INTEGER     CHECK (sample_rate_hz IS NULL OR sample_rate_hz > 0),
    channels         SMALLINT    CHECK (channels IS NULL OR channels > 0),
    duration_ms      BIGINT      CHECK (duration_ms IS NULL OR duration_ms > 0),
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_accessed_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    hit_count        BIGINT      NOT NULL DEFAULT 0 CHECK (hit_count >= 0),
    PRIMARY KEY (provider_id, external_id),
    UNIQUE (relative_path)
);

CREATE INDEX playback_cache_entries_last_accessed_idx
    ON playback_cache_entries (last_accessed_at);
