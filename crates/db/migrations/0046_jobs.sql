-- Minimal durable Postgres job queue replacing `awa`.
-- Zero idle writes: workers wake on `LISTEN whio_jobs` and claim with
-- `FOR UPDATE SKIP LOCKED`.

CREATE TABLE IF NOT EXISTS jobs (
    id           BIGSERIAL PRIMARY KEY,
    queue        TEXT NOT NULL,
    kind         TEXT NOT NULL,
    args         JSONB NOT NULL,
    dedup_key    TEXT,
    status       TEXT NOT NULL DEFAULT 'pending'
                 CHECK (status IN ('pending', 'running', 'completed', 'failed', 'cancelled')),
    priority     SMALLINT NOT NULL DEFAULT 2,
    attempts     SMALLINT NOT NULL DEFAULT 0,
    max_attempts SMALLINT NOT NULL DEFAULT 5,
    lease_secs   INTEGER NOT NULL DEFAULT 300,
    run_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    locked_at    TIMESTAMPTZ,
    last_error   TEXT,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    finished_at  TIMESTAMPTZ
);

CREATE INDEX IF NOT EXISTS idx_jobs_claim
    ON jobs (queue, priority ASC, run_at ASC, id ASC)
    WHERE status = 'pending';

CREATE UNIQUE INDEX IF NOT EXISTS idx_jobs_dedup
    ON jobs (queue, kind, dedup_key)
    WHERE dedup_key IS NOT NULL AND status IN ('pending', 'running');

CREATE UNIQUE INDEX IF NOT EXISTS idx_jobs_cron_slot
    ON jobs (queue, kind, dedup_key)
    WHERE dedup_key LIKE 'cron:%';

-- Clean up old `awa` schema if present.
DROP SCHEMA IF EXISTS awa CASCADE;
