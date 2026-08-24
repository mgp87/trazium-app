-- 0012 · Finding the runs a stopped process left behind.
--
-- Recovery is the one job that is not on behalf of a tenant: at boot, nobody is
-- signed in and there is no request to take an `app.tenant_id` from, yet every
-- organisation's interrupted runs have to be found. RLS correctly gives the app
-- role nothing in that situation — a connection with no tenant reads no rows —
-- so this is the third and last SECURITY DEFINER function, alongside token
-- lookup (0008) and session resolution (0011).
--
-- It is narrow the same way they are: it returns only runs that are actually
-- unfinished, only the columns needed to continue one, and nothing that
-- identifies a person. The engine sets `app.tenant_id` per run before it writes
-- anything, so every append it makes is still confined by RLS.

CREATE OR REPLACE FUNCTION app_interrupted_runs()
RETURNS TABLE (out_run_id uuid, out_org_id uuid, out_content jsonb)
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = public
AS $$
  SELECT r.id, r.org_id, d.content
    FROM runs r
    JOIN definitions d
      ON d.org_id = r.org_id AND d.def_hash = r.def_hash
   WHERE r.state IN ('pending', 'running')
   ORDER BY r.started_at
$$;

REVOKE ALL ON FUNCTION app_interrupted_runs() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_interrupted_runs() TO trazium_app;
