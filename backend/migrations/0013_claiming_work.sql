-- 0013 · Claiming work, without stealing anybody's slots.
--
-- The queue is Postgres, not Redis: one datastore to operate, one transaction
-- around "claim this run and record that I did", and a claim that dies with the
-- worker that made it. `FOR UPDATE SKIP LOCKED` is what makes several workers
-- pull from the same queue without coordinating.
--
-- Per-tenant concurrency is the harder half. Counting a tenant's in-flight runs
-- and then claiming is a race: two workers can both read "2 of 3" and both
-- claim, and a customer paying for three slots gets four. So a claim takes an
-- advisory lock on the organisation first — held for the microseconds the claim
-- takes, and only against other claims *for the same tenant*, so it costs
-- nothing in throughput and removes the race entirely.
--
-- SECURITY DEFINER for the same reason recovery is (0012): a worker polls
-- before any request has named a tenant, and RLS correctly gives an unscoped
-- connection nothing. What it returns is one run and the definition to execute
-- — the worker sets `app.tenant_id` from that before it writes a single event.

-- A run is queued once. Retrying is `available_at` moving, never a second row.
CREATE UNIQUE INDEX IF NOT EXISTS run_queue_run_idx ON run_queue (run_id);
CREATE INDEX IF NOT EXISTS run_queue_org_idx ON run_queue (org_id) WHERE claimed_at IS NULL;

CREATE OR REPLACE FUNCTION app_claim_run(p_worker text)
RETURNS TABLE (out_run_id uuid, out_org_id uuid, out_content jsonb)
LANGUAGE plpgsql
VOLATILE
SECURITY DEFINER
SET search_path = public
AS $$
DECLARE
  v_org     uuid;
  v_limit   integer;
  v_running integer;
  v_queue   bigint;
  v_run     uuid;
BEGIN
  /* Oldest waiting work first, organisation by organisation. A tenant at its
     limit is skipped rather than blocking the rest — one busy customer must
     never be able to stall everybody else's queue. */
  FOR v_org IN
    SELECT DISTINCT q.org_id
      FROM run_queue q
     WHERE q.claimed_at IS NULL AND q.available_at <= now()
     ORDER BY q.org_id
  LOOP
    PERFORM pg_advisory_xact_lock(hashtextextended(v_org::text, 0));

    v_limit := COALESCE(
      (SELECT t.concurrency FROM tenant_limits t WHERE t.org_id = v_org),
      5  -- the early-access default, for an org billing has not reached yet
    );

    /* In flight means claimed and not finished. Reading it from the queue
       rather than from `runs.state` closes the window between a claim and the
       state moving to `running`. */
    SELECT count(*) INTO v_running
      FROM run_queue q JOIN runs r ON r.id = q.run_id
     WHERE q.org_id = v_org
       AND q.claimed_at IS NOT NULL
       AND r.state NOT IN ('completed', 'failed', 'cancelled');

    CONTINUE WHEN v_running >= v_limit;

    SELECT q.id, q.run_id INTO v_queue, v_run
      FROM run_queue q
     WHERE q.org_id = v_org AND q.claimed_at IS NULL AND q.available_at <= now()
     ORDER BY q.available_at, q.id
     FOR UPDATE SKIP LOCKED
     LIMIT 1;

    CONTINUE WHEN v_run IS NULL;

    UPDATE run_queue
       SET claimed_by = p_worker, claimed_at = now(), attempts = attempts + 1
     WHERE id = v_queue;

    RETURN QUERY
      SELECT r.id, r.org_id, d.content
        FROM runs r JOIN definitions d
          ON d.org_id = r.org_id AND d.def_hash = r.def_hash
       WHERE r.id = v_run;
    RETURN;
  END LOOP;
END
$$;

REVOKE ALL ON FUNCTION app_claim_run(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_claim_run(text) TO trazium_app;

-- How many slots a tenant is using and how many it has. One query for the
-- header counter, and the same numbers the limiter enforces.
CREATE OR REPLACE FUNCTION app_slots(p_org uuid)
RETURNS TABLE (out_running bigint, out_queued bigint, out_concurrency integer)
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = public
AS $$
  SELECT
    (SELECT count(*) FROM run_queue q JOIN runs r ON r.id = q.run_id
      WHERE q.org_id = p_org AND q.claimed_at IS NOT NULL
        AND r.state NOT IN ('completed', 'failed', 'cancelled')),
    (SELECT count(*) FROM run_queue q
      WHERE q.org_id = p_org AND q.claimed_at IS NULL),
    COALESCE((SELECT t.concurrency FROM tenant_limits t WHERE t.org_id = p_org), 5)
$$;

REVOKE ALL ON FUNCTION app_slots(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_slots(uuid) TO trazium_app;

-- Releasing the claims of workers that are not coming back is a system job,
-- not a tenant's: it runs at boot, before any request has named one, and it has
-- to reach every organisation. The run itself is untouched — the engine resumes
-- it from the log — so all this does is make the work claimable again.
CREATE OR REPLACE FUNCTION app_release_stale_claims(p_seconds double precision)
RETURNS bigint
LANGUAGE plpgsql
VOLATILE
SECURITY DEFINER
SET search_path = public
AS $$
DECLARE
  v_freed bigint;
BEGIN
  UPDATE run_queue
     SET claimed_by = NULL, claimed_at = NULL
   WHERE claimed_at IS NOT NULL
     AND claimed_at < now() - make_interval(secs => p_seconds);
  GET DIAGNOSTICS v_freed = ROW_COUNT;
  RETURN v_freed;
END
$$;

REVOKE ALL ON FUNCTION app_release_stale_claims(double precision) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_release_stale_claims(double precision) TO trazium_app;
