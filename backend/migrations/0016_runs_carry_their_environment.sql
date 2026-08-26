-- 0016 · A claimed run says which environment it belongs to.
--
-- A definition names `{{secrets.anthropic_api_key}}`; which value that is
-- depends on where the run is executing. The worker resolving it has no request
-- to read the environment from — it has a claim — so the two functions that
-- hand work to a worker now hand over `env_slug` as well.
--
-- Replacing rather than altering: a function signature that gains a column is a
-- new function to Postgres, and CREATE OR REPLACE cannot change a return type.

DROP FUNCTION IF EXISTS app_claim_run(text);
CREATE FUNCTION app_claim_run(p_worker text)
RETURNS TABLE (out_run_id uuid, out_org_id uuid, out_env text, out_content jsonb)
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
  FOR v_org IN
    SELECT DISTINCT q.org_id
      FROM run_queue q
     WHERE q.claimed_at IS NULL AND q.available_at <= now()
     ORDER BY q.org_id
  LOOP
    PERFORM pg_advisory_xact_lock(hashtextextended(v_org::text, 0));

    v_limit := COALESCE(
      (SELECT t.concurrency FROM tenant_limits t WHERE t.org_id = v_org),
      5
    );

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
      SELECT r.id, r.org_id, r.env_slug, d.content
        FROM runs r JOIN definitions d
          ON d.org_id = r.org_id AND d.def_hash = r.def_hash
       WHERE r.id = v_run;
    RETURN;
  END LOOP;
END
$$;

REVOKE ALL ON FUNCTION app_claim_run(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_claim_run(text) TO trazium_app;

DROP FUNCTION IF EXISTS app_interrupted_runs();
CREATE FUNCTION app_interrupted_runs()
RETURNS TABLE (out_run_id uuid, out_org_id uuid, out_env text, out_content jsonb)
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = public
AS $$
  SELECT r.id, r.org_id, r.env_slug, d.content
    FROM runs r
    JOIN definitions d
      ON d.org_id = r.org_id AND d.def_hash = r.def_hash
   WHERE r.state IN ('pending', 'running')
   ORDER BY r.started_at
$$;

REVOKE ALL ON FUNCTION app_interrupted_runs() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_interrupted_runs() TO trazium_app;
