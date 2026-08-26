-- 0017 · Deciding an approval, from an email nobody signed into.
--
-- A link in an email carries no session. It carries a token signed for exactly
-- one approval — but the signature covers the tenant, and the tenant is what
-- RLS needs before it will show anything, so there is a chicken and an egg. The
-- run itself resolves it: one id in, one organisation out, and the signature
-- still has to hold afterwards. Nothing else is returned.
--
-- The sweep is the other side of it. A timeout is a decision the definition
-- made in advance, and finding overdue approvals crosses tenants before anyone
-- is signed in — the same shape as recovery (0012) and the reaper (0013).

CREATE OR REPLACE FUNCTION app_org_of_run(p_run uuid)
RETURNS TABLE (out_org_id uuid)
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = public
AS $$
  SELECT r.org_id FROM runs r WHERE r.id = p_run
$$;

REVOKE ALL ON FUNCTION app_org_of_run(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_org_of_run(uuid) TO trazium_app;

-- Approvals nobody decided in time. The deadline comes from the
-- `approval.requested` event, which is where the definition's `timeout_minutes`
-- was recorded — so a promotion that changes the timeout changes it for runs
-- that start afterwards and not for one already waiting, which is the answer a
-- person who is mid-decision would expect.
CREATE OR REPLACE FUNCTION app_overdue_approvals()
RETURNS TABLE (out_run_id uuid, out_org_id uuid, out_seq bigint)
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = public
AS $$
  SELECT a.run_id, a.org_id, a.seq
    FROM approvals a
    JOIN events e
      ON e.run_id = a.run_id
     AND e.event_type = 'approval.requested'
     AND e.node = a.node
   WHERE a.decided_at IS NULL
     AND (e.payload ->> 'timeout_minutes') IS NOT NULL
     AND a.requested_at
         < now() - make_interval(mins => (e.payload ->> 'timeout_minutes')::int)
$$;

REVOKE ALL ON FUNCTION app_overdue_approvals() FROM PUBLIC;
GRANT EXECUTE ON FUNCTION app_overdue_approvals() TO trazium_app;
