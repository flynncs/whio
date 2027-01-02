CREATE EXTENSION IF NOT EXISTS pg_trgm;

CREATE OR REPLACE FUNCTION whio_search_fold(input text)
RETURNS text
LANGUAGE sql
IMMUTABLE
STRICT
PARALLEL SAFE
AS $$
    SELECT normalize(
        regexp_replace(
            normalize(
                translate(
                    lower(regexp_replace(normalize(input, NFC), '\s+', ' ', 'g')),
                    U&'\2019\2018\02BC\2013\2014\2011',
                    U&'\0027\0027\0027\002D\002D\002D'
                ),
                NFD
            ),
            U&'[\0300-\036F]',
            '',
            'g'
        ),
        NFC
    )
$$;

ALTER TABLE tracks
    ADD COLUMN IF NOT EXISTS title_search text
        GENERATED ALWAYS AS (whio_search_fold(title_normalized)) STORED;

ALTER TABLE albums
    ADD COLUMN IF NOT EXISTS title_search text
        GENERATED ALWAYS AS (whio_search_fold(title_normalized)) STORED;

ALTER TABLE artists
    ADD COLUMN IF NOT EXISTS name_search text
        GENERATED ALWAYS AS (whio_search_fold(name_normalized)) STORED;

ALTER TABLE track_artist_credits
    ADD COLUMN IF NOT EXISTS name_search text
        GENERATED ALWAYS AS (whio_search_fold(name)) STORED;

DROP INDEX IF EXISTS tracks_title_trgm_idx;
DROP INDEX IF EXISTS albums_title_trgm_idx;
DROP INDEX IF EXISTS artists_name_trgm_idx;

CREATE INDEX IF NOT EXISTS tracks_title_search_trgm_idx
    ON tracks USING gin (title_search gin_trgm_ops);
CREATE INDEX IF NOT EXISTS albums_title_search_trgm_idx
    ON albums USING gin (title_search gin_trgm_ops);
CREATE INDEX IF NOT EXISTS artists_name_search_trgm_idx
    ON artists USING gin (name_search gin_trgm_ops);
CREATE INDEX IF NOT EXISTS track_artist_credits_name_search_trgm_idx
    ON track_artist_credits USING gin (name_search gin_trgm_ops);

CREATE INDEX IF NOT EXISTS tracks_created_at_id_idx
    ON tracks (created_at DESC, id);
CREATE INDEX IF NOT EXISTS albums_created_at_id_idx
    ON albums (created_at DESC, id);
CREATE INDEX IF NOT EXISTS track_sources_provider_track_idx
    ON track_sources (provider_id, track_id);
CREATE INDEX IF NOT EXISTS album_sources_provider_album_idx
    ON album_sources (provider_id, album_id);
