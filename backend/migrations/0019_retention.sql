-- 0019 · Letting go of old runs, without lying about the ones that remain.
--
-- Retention is the only thing in this product that deletes evidence, so it is
-- the one that has to be most careful about what it means.
--
-- **Whole runs, never parts of one.** An event carries the hash of the one
-- before it. Delete the first fifty events of a chain and the rest are still
-- there, still hashed, and no longer verifiable — `verify` would report a
-- divergence at the first surviving event, and it would be right: the record
-- no longer adds up. A product whose retention policy manufactures divergences
-- is a product that has taught its customers to ignore them. So this deletes a
-- run entirely or not at all.
--
-- **Finished runs only.** A run still going, still waiting for a person, or
-- still claimable has a chain that is still growing. Age is not a reason to
-- take it.
--
-- **The application role still cannot delete an event.** 0007 revoked that and
-- this does not give it back. Retention happens through this function, which
-- is `SECURITY DEFINER`, takes an organisation and a cutoff, and does exactly
-- one thing — the same shape as every other pre-tenant operation in this
-- schema. The difference between "the app cannot delete events" and "the app
-- calls one audited function that deletes whole expired runs" is the whole
-- security argument, and it only holds while the function stays narrow.

CREATE OR REPLACE FUNCTION app_expire_runs(
  p_org    uuid,
  p_before timestamptz,
  -- A ceiling per call, so a first sweep over a year of history is several
  -- small transactions rather than one that holds locks for minutes.
  p_limit  integer DEFAULT 500
)
RETURNS TABLE (out_runs bigint, out_events bigint)
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public
AS $$
DECLARE
  v_runs uuid[];
  v_events bigint;
BEGIN
  /* Terminal runs only, oldest first. `started_at` rather than `ended_at`
     because that is what a retention window means to a customer: how far back
     the record goes, not how long each run took. */
  SELECT array_agg(id) INTO v_runs
  FROM (
    SELECT r.id
      FROM runs r
     WHERE r.org_id = p_org
       AND r.started_at < p_before
       AND r.state IN ('completed', 'failed', 'cancelled')
     ORDER BY r.started_at
     LIMIT p_limit
  ) old;

  IF v_runs IS NULL THEN
    RETURN QUERY SELECT 0::bigint, 0::bigint;
    RETURN;
  END IF;

  /* The chain first, then the head, then the row. In this order because a
     chain head without its events is a run that looks verifiable and is not —
     and if this transaction dies halfway, it dies with the events still
     present rather than with a head pointing at nothing. */
  WITH gone AS (
    DELETE FROM events WHERE org_id = p_org AND run_id = ANY(v_runs) RETURNING 1
  )
  SELECT count(*) INTO v_events FROM gone;

  DELETE FROM chain_heads WHERE org_id = p_org AND run_id = ANY(v_runs);
  DELETE FROM run_queue   WHERE org_id = p_org AND run_id = ANY(v_runs);
  DELETE FROM approvals   WHERE org_id = p_org AND run_id = ANY(v_runs);
  DELETE FROM runs        WHERE org_id = p_org AND id = ANY(v_runs);

  RETURN QUERY SELECT array_length(v_runs, 1)::bigint, v_events;
END
$$;

REVOKE ALL ON FUNCTION app_expire_runs(uuid, timestamptz, integer) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_expire_runs(uuid, timestamptz, integer) TO trazium_app;

-- Which organisations have anything to expire, and how far back each keeps.
--
-- Crosses tenants, like recovery (0012) and the reaper (0013), and for the
-- same reason: a nightly sweep runs before anybody has signed in. It returns
-- an id and a number of days and nothing else.
CREATE OR REPLACE FUNCTION app_retention_windows()
RETURNS TABLE (out_org_id uuid, out_days integer)
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = public
AS $$
  SELECT o.id, coalesce(l.retention_days, 90)
    FROM orgs o
    LEFT JOIN tenant_limits l ON l.org_id = o.id
$$;

REVOKE ALL ON FUNCTION app_retention_windows() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_retention_windows() TO trazium_app;

-- How many runs an organisation has started this calendar month.
--
-- Counted rather than kept in a column: a counter and a table that can
-- disagree will, and the answer to "how many runs did we do" should come from
-- the runs. The index makes it a range scan.
CREATE INDEX IF NOT EXISTS runs_org_started_idx ON runs (org_id, started_at DESC);
