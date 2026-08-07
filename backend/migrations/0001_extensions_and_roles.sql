-- 0001 · Extensions, roles, and the tenant helper.
--
-- Run order matters and every file is idempotent from zero (sqlx tracks them
-- in _sqlx_migrations; the dev compose applies them via initdb, which runs
-- them once on an empty volume — same order, same result).

-- gen_random_uuid() is core since Postgres 13; no extension needed.
-- pg_partman manages the monthly `events` partitions in production. It is not
-- in the vanilla docker image, so these migrations use native declarative
-- partitioning with a DEFAULT partition; pg_partman takes over the same parent
-- table when installed. Retention stays a partition drop either way.

-- The application role. The api and runtime connect as this role, never as
-- the migration owner — the append-only grant on `events` (0007) only means
-- something if nothing else ever connects.
DO $$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'trazium_app') THEN
    -- Dev password. Production sets its own: ALTER ROLE trazium_app PASSWORD …
    CREATE ROLE trazium_app LOGIN PASSWORD 'trazium_app';
  END IF;
END
$$;

-- The tenant of the current request. The api middleware issues
--   SET LOCAL app.tenant_id = '<org uuid>'
-- per request; every RLS policy compares against this. NULL (no setting)
-- matches no rows, so a connection that forgot to set the tenant reads
-- nothing rather than everything.
CREATE OR REPLACE FUNCTION app_current_tenant() RETURNS uuid
LANGUAGE sql STABLE PARALLEL SAFE AS
$$ SELECT NULLIF(current_setting('app.tenant_id', true), '')::uuid $$;
